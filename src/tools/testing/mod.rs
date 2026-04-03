use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "TestingPermission".to_string(),
        capability_id: "testing_permission".to_string(),
        alias_names: vec!["testing_permission".to_string()],
        description: "Return the current permission mode for tests.".to_string(),
        permission: ToolPermission::Read,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Stub,
        input_schema: json!({"type":"object","properties":{"requires":{"type":"string"}}}),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let required = input["requires"]
        .as_str()
        .map(parse_permission_mode)
        .transpose()?;
    let allowed = required.is_none_or(|required| ctx.permission_mode >= required);
    Ok(ToolOutput {
        success: allowed,
        content: ctx.permission_mode.as_str().to_string(),
        data: json!({"permission_mode": ctx.permission_mode.as_str(), "allowed": allowed}),
        truncated: false,
    })
}

fn parse_permission_mode(value: &str) -> Result<PermissionMode> {
    Ok(match value {
        "read_only" | "read-only" => PermissionMode::ReadOnly,
        "workspace_write" | "workspace-write" | "default" => PermissionMode::WorkspaceWrite,
        "danger_full_access" | "danger-full-access" => PermissionMode::DangerFullAccess,
        other => anyhow::bail!("unsupported permission mode `{other}`"),
    })
}
