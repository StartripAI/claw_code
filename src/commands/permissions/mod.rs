use anyhow::Result;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine, input: &str) -> Result<String> {
    if let Some((_, rest)) = input.split_once(' ') {
        let mode = rest.trim();
        if !mode.is_empty() {
            engine.runtime_mut().configure("permissions", mode).await?;
        }
    }
    Ok(serde_json::to_string_pretty(
        &engine.runtime().permissions_report(),
    )?)
}
