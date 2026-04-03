use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "Sleep".to_string(),
        capability_id: "sleep".to_string(),
        alias_names: vec!["sleep".to_string()],
        description: "Wait for a specified duration without a shell subprocess.".to_string(),
        permission: ToolPermission::Orchestration,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{"duration_ms":{"type":"integer","minimum":0},"millis":{"type":"integer","minimum":0}}
        }),
    }
}

pub async fn execute(_ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let duration_ms = input["duration_ms"]
        .as_u64()
        .or_else(|| input["millis"].as_u64())
        .unwrap_or(0);
    tokio::time::sleep(std::time::Duration::from_millis(duration_ms)).await;
    Ok(ToolOutput {
        success: true,
        content: format!("slept {}ms", duration_ms),
        data: json!({"duration_ms": duration_ms}),
        truncated: false,
    })
}
