use anyhow::Result;
use serde_json::{Value, json};

use crate::query_engine::QueryEngine;

pub async fn status(engine: &QueryEngine) -> Result<Value> {
    let output = engine.run_tool("ListMcpResources", json!({})).await?;
    let resources =
        serde_json::from_str::<Value>(&output.content).unwrap_or_else(|_| output.data.clone());
    Ok(json!({
        "resources": resources,
        "success": output.success,
        "truncated": output.truncated,
    }))
}
