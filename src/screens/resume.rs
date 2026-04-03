use anyhow::Result;
use serde_json::Value;

use crate::{history, query_engine::QueryEngine};

pub async fn render(engine: &QueryEngine) -> Result<Value> {
    Ok(serde_json::to_value(history::list(engine).await?)?)
}
