use serde_json::{Value, json};

use crate::query_engine::QueryEngine;

pub fn summarize(engine: &QueryEngine) -> Value {
    let usage = &engine.runtime().session.usage;
    json!({
        "input_tokens": usage.input_tokens,
        "output_tokens": usage.output_tokens,
        "total_tokens": usage.input_tokens + usage.output_tokens,
    })
}
