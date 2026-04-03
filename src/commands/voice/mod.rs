use anyhow::Result;
use serde_json::json;

pub fn run() -> Result<String> {
    Ok(serde_json::to_string_pretty(&json!({
        "entrypoint": "voice",
        "service": "openai-transcription-or-text-passthrough",
    }))?)
}
