use anyhow::Result;

pub async fn run() -> Result<String> {
    Ok(serde_json::to_string_pretty(
        &crate::bridge::status().await?,
    )?)
}
