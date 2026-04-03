use anyhow::Result;
use serde_json::json;

use crate::query_engine::QueryEngine;

pub fn run(engine: &mut QueryEngine, input: &str) -> Result<String> {
    let arg = input
        .split_once(' ')
        .map(|(_, rest)| rest.trim())
        .unwrap_or("");
    if !arg.is_empty() {
        engine
            .runtime_mut()
            .set_worktree_mode(matches!(arg, "on" | "true" | "enable"));
    }
    Ok(serde_json::to_string_pretty(&json!({
        "worktree_mode": engine.runtime().session.worktree_mode,
    }))?)
}
