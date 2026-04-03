use anyhow::Result;
use serde_json::Value;

use crate::query_engine::QueryEngine;

pub async fn run(engine: &QueryEngine) -> Result<Value> {
    crate::services::mcp::status(engine).await
}
