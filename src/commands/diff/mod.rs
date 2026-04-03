use anyhow::Result;
use serde_json::json;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &QueryEngine) -> Result<String> {
    let diff = engine.runtime().review_diff().await?;
    Ok(serde_json::to_string_pretty(&json!({ "diff": diff }))?)
}
