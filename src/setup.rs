use anyhow::Result;
use serde_json::{Value, json};
use std::path::Path;

pub const FEATURE_FLAGS: &[&str] = &[
    "PROACTIVE",
    "KAIROS",
    "BRIDGE_MODE",
    "DAEMON",
    "VOICE_MODE",
    "AGENT_TRIGGERS",
    "MONITOR_TOOL",
];

pub async fn startup_prefetch(cwd: &Path) -> Result<Value> {
    let config_path = runtime::AppConfig::config_path(cwd);
    Ok(json!({
        "cwd": cwd,
        "config_path": config_path,
        "feature_flags": FEATURE_FLAGS,
    }))
}

pub fn feature_flags() -> &'static [&'static str] {
    FEATURE_FLAGS
}
