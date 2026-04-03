use serde_json::{Value, json};

pub fn status() -> Value {
    json!({
        "sources": ["ANTHROPIC_API_KEY", "OPENAI_API_KEY"],
        "strategy": "env-or-configured-provider-key",
    })
}
