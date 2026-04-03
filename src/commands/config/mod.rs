use anyhow::Result;
use serde_json::json;

use crate::query_engine::QueryEngine;

pub fn run(engine: &QueryEngine) -> Result<String> {
    Ok(serde_json::to_string_pretty(&json!({
        "model": engine.runtime().config.provider.model,
        "permission_mode": engine.runtime().config.permission_mode.as_str(),
        "oauth": crate::services::oauth::status(),
    }))?)
}
