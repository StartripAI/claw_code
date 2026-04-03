use anyhow::Result;

use crate::query_engine::QueryEngine;

pub async fn launch(engine: &mut QueryEngine, prompt: &str) -> Result<String> {
    engine.user_prompt(prompt).await
}
