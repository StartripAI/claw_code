use serde_json::{Value, json};

pub fn snapshot() -> Value {
    json!({
        "stage": "bootstrap",
        "feature_flags": crate::setup::feature_flags(),
    })
}
