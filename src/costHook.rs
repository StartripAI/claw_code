use serde_json::Value;

use crate::{cost_tracker, query_engine::QueryEngine};

pub fn hook_payload(engine: &QueryEngine) -> Value {
    cost_tracker::summarize(engine)
}
