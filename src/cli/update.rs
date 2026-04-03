use serde_json::{Value, json};

pub fn status() -> Value {
    json!({
        "strategy": "cargo-build-release",
        "binary": "claw-cli",
    })
}
