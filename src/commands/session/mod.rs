use anyhow::Result;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &QueryEngine) -> Result<String> {
    Ok(serde_json::to_string_pretty(
        &engine.runtime().session_report().await?,
    )?)
}
