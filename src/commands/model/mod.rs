use anyhow::Result;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine, input: &str) -> Result<String> {
    if let Some((_, rest)) = input.split_once(' ') {
        let model = rest.trim();
        if !model.is_empty() {
            engine.runtime_mut().configure("model", model).await?;
        }
    }
    Ok(serde_json::to_string_pretty(
        &engine.runtime().status_report(),
    )?)
}
