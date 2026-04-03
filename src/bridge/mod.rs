#[path = "bridgeMain.rs"]
pub mod bridge_main;
#[path = "bridgeMessaging.rs"]
pub mod bridge_messaging;
#[path = "bridgePermissionCallbacks.rs"]
pub mod bridge_permission_callbacks;
#[path = "replBridge.rs"]
pub mod repl_bridge;
#[path = "sessionRunner.rs"]
pub mod session_runner;

use anyhow::Result;
use serde_json::{Value, json};

pub fn module_names() -> &'static [&'static str] {
    &[
        "bridgeMain",
        "bridgeMessaging",
        "bridgePermissionCallbacks",
        "replBridge",
        "sessionRunner",
    ]
}

pub async fn status() -> Result<Value> {
    let boot = bridge_main::bootstrap().await?;
    Ok(json!({
        "modules": module_names(),
        "boot": boot,
    }))
}
