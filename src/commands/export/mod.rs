use anyhow::Result;
use serde_json::json;
use std::path::PathBuf;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &QueryEngine, input: &str) -> Result<String> {
    let path = input
        .split_once(' ')
        .map(|(_, rest)| rest.trim())
        .filter(|rest| !rest.is_empty())
        .map(PathBuf::from);
    let exported = engine.runtime().export_session(path).await?;
    Ok(serde_json::to_string_pretty(
        &json!({ "exported_to": exported }),
    )?)
}
