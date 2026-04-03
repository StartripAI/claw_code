use anyhow::Result;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginEvent {
    pub name: String,
    pub session_id: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub payload: Value,
}

#[async_trait]
pub trait PluginHook: Send + Sync {
    async fn on_event(&self, event: &PluginEvent) -> Result<()>;
}

#[derive(Clone, Default)]
pub struct PluginManager {
    hooks: Vec<Arc<dyn PluginHook>>,
}

impl PluginManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn built_in(log_dir: PathBuf) -> Self {
        let mut manager = Self::new();
        manager.register(AuditLogPlugin { log_dir });
        manager
    }

    pub fn register<T>(&mut self, hook: T)
    where
        T: PluginHook + 'static,
    {
        self.hooks.push(Arc::new(hook));
    }

    pub async fn emit(&self, event: PluginEvent) -> Result<()> {
        for hook in &self.hooks {
            hook.on_event(&event).await?;
        }
        Ok(())
    }
}

pub struct AuditLogPlugin {
    log_dir: PathBuf,
}

#[async_trait]
impl PluginHook for AuditLogPlugin {
    async fn on_event(&self, event: &PluginEvent) -> Result<()> {
        tokio::fs::create_dir_all(&self.log_dir).await?;
        let path = self.log_dir.join(format!("{}.jsonl", event.session_id));
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await?;
        let line = serde_json::to_string(event)?;
        file.write_all(line.as_bytes()).await?;
        file.write_all(b"\n").await?;
        Ok(())
    }
}
