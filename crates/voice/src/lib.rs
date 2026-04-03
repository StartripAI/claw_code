use anyhow::{Context, Result, anyhow};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptionRequest {
    pub path: PathBuf,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Clone, Default)]
pub struct VoiceService;

impl VoiceService {
    pub async fn transcribe(&self, request: TranscriptionRequest) -> Result<String> {
        let extension = request
            .path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if matches!(extension, "txt" | "md") {
            return Ok(tokio::fs::read_to_string(&request.path).await?);
        }

        let api_key = std::env::var("OPENAI_API_KEY")
            .context("OPENAI_API_KEY is required for audio transcription")?;
        let bytes = tokio::fs::read(&request.path).await?;
        let file_name = request
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("audio.bin")
            .to_string();
        let form = multipart::Form::new()
            .text(
                "model",
                request
                    .model
                    .unwrap_or_else(|| "gpt-4o-mini-transcribe".to_string()),
            )
            .part("file", multipart::Part::bytes(bytes).file_name(file_name));
        let response: Value = reqwest::Client::new()
            .post("https://api.openai.com/v1/audio/transcriptions")
            .bearer_auth(api_key)
            .multipart(form)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        response["text"]
            .as_str()
            .map(ToString::to_string)
            .ok_or_else(|| anyhow!("transcription response did not include text"))
    }
}
