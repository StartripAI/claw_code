use serde_json::{Value, json};

use crate::query_engine::QueryEngine;

pub fn task_surface(engine: &QueryEngine) -> Value {
    let runtime = engine.runtime();
    json!({
        "session_id": runtime.session.id,
        "plan_mode": runtime.session.plan_mode,
        "worktree_mode": runtime.session.worktree_mode,
        "memory_items": runtime.session.memory.len(),
    })
}
