use serde_json::{Value, json};

use crate::{context, query_engine::QueryEngine};

pub fn summarize(engine: &QueryEngine) -> Value {
    let snapshot = context::gather(engine);
    json!({
        "cwd": snapshot.cwd,
        "session_id": snapshot.session_id,
        "model": snapshot.model,
    })
}
