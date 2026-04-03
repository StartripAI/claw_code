use serde_json::{Value, json};

use crate::query_engine::QueryEngine;

pub fn session(engine: &QueryEngine) -> Value {
    json!({
        "session_id": engine.runtime().session.id,
        "updated_at": engine.runtime().session.updated_at,
        "message_count": engine.runtime().session.messages.len(),
    })
}
