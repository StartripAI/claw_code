use serde_json::{Value, json};

use crate::{context, query_engine::QueryEngine, setup};

pub fn render(engine: &QueryEngine) -> Value {
    let snapshot = context::gather(engine);
    json!({
        "context": snapshot,
        "feature_flags": setup::feature_flags(),
    })
}
