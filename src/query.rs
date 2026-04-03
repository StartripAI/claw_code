use anyhow::Result;
use runtime::PromptExecution;

use crate::query_engine::QueryEngine;

pub async fn execute(engine: &mut QueryEngine, prompt: &str) -> Result<PromptExecution> {
    engine.execute(prompt).await
}
