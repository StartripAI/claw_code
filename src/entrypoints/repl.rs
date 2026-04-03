use anyhow::Result;

use crate::query_engine::QueryEngine;

pub async fn prompt(engine: &mut QueryEngine, input: &str) -> Result<String> {
    engine.user_prompt(input).await
}
