use anyhow::Result;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine) -> Result<String> {
    Ok(serde_json::to_string_pretty(
        &crate::services::compact::run(engine).await?,
    )?)
}
