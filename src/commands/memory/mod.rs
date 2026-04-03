use anyhow::Result;
use serde_json::json;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine, input: &str) -> Result<String> {
    if let Some((_, rest)) = input.split_once(' ') {
        let entry = rest.trim();
        if !entry.is_empty() {
            engine.runtime_mut().add_memory(entry.to_string());
            engine.runtime_mut().save_session().await?;
        }
    }
    Ok(serde_json::to_string_pretty(&json!({
        "entries": engine.runtime().memories(),
    }))?)
}
