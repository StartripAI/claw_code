use anyhow::Result;
use serde_json::{Value, json};
use std::path::PathBuf;

pub async fn transcribe(path: String) -> Result<Value> {
    let text = ::voice::VoiceService
        .transcribe(::voice::TranscriptionRequest {
            path: PathBuf::from(&path),
            model: None,
        })
        .await?;
    Ok(json!({ "path": path, "text": text }))
}
