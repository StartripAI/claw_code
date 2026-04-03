use serde_json::{Value, json};

use crate::query_engine::QueryEngine;

pub fn status(engine: &QueryEngine) -> Value {
    json!({
        "session_id": engine.runtime().session.id,
        "data_dir": engine.runtime().config.data_dir,
        "manager": "built_in",
    })
}
