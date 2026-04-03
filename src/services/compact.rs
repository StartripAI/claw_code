use anyhow::Result;
use serde_json::Value;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &mut QueryEngine) -> Result<Value> {
    engine.runtime_mut().compact_session().await
}
