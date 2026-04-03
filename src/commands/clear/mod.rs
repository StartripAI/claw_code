use anyhow::Result;
use serde_json::json;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine) -> Result<String> {
    let previous = engine.runtime_mut().clear_session().await?;
    Ok(serde_json::to_string_pretty(&json!({
        "cleared_session": previous,
        "current_session": engine.runtime().session.id,
    }))?)
}
