use anyhow::Result;

use crate::query_engine::QueryEngine;

pub fn run(engine: &QueryEngine) -> Result<String> {
    Ok(serde_json::to_string_pretty(&serde_json::to_value(
        crate::context::gather(engine),
    )?)?)
}
