use anyhow::Result;
use serde_json::json;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine, input: &str) -> Result<String> {
    let mut parts = input.split_whitespace();
    let command = parts.next().unwrap_or_default().trim_start_matches('/');
    let arg = parts.next();

    if command == "resume"
        && let Some(id) = arg
    {
        engine.runtime_mut().resume_session(id).await?;
        return Ok(serde_json::to_string_pretty(
            &json!({ "resumed": id, "current": engine.runtime().session.id }),
        )?);
    }

    Ok(serde_json::to_string_pretty(
        &engine.runtime().session_report().await?,
    )?)
}
