use anyhow::Result;
use serde_json::{Value, json};

use super::{bridge_messaging, bridge_permission_callbacks, repl_bridge, session_runner};

pub async fn bootstrap() -> Result<Value> {
    let (bridge, _inbox) = ::bridge::InProcessBridge::new(32);
    bridge
        .publish("mirror_boot", json!({"ready": true}))
        .await?;
    Ok(json!({
        "protocols": bridge_messaging::protocol_names(),
        "permission_callbacks": bridge_permission_callbacks::callback_names(),
        "repl": repl_bridge::transport_names(),
        "runner": session_runner::runner_name(),
    }))
}
