use anyhow::Result;
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteJob {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub prompt: String,
}

#[derive(Clone)]
pub struct RemoteQueue {
    path: PathBuf,
}

impl Default for RemoteQueue {
    fn default() -> Self {
        let base_dir = ProjectDirs::from("ai", "startrip", "clawcode")
            .map(|dirs| dirs.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".claw/state"));
        Self {
            path: base_dir.join("remote-queue.jsonl"),
        }
    }
}

impl RemoteQueue {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub async fn enqueue(&self, prompt: impl Into<String>) -> Result<RemoteJob> {
        if let Some(parent) = self.path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let job = RemoteJob {
            id: Uuid::new_v4().to_string(),
            created_at: Utc::now(),
            prompt: prompt.into(),
        };
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .await?;
        file.write_all(serde_json::to_string(&job)?.as_bytes())
            .await?;
        file.write_all(b"\n").await?;
        Ok(job)
    }

    pub async fn list(&self) -> Result<Vec<RemoteJob>> {
        let file = match tokio::fs::File::open(&self.path).await {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut jobs = Vec::new();
        let mut lines = BufReader::new(file).lines();
        while let Some(line) = lines.next_line().await? {
            jobs.push(serde_json::from_str(&line)?);
        }
        Ok(jobs)
    }
}
