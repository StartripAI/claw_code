use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "EnterPlanMode".to_string(),
        capability_id: "plan_mode".to_string(),
        alias_names: vec!["enter_plan_mode".to_string()],
        description: "Enable session-local plan mode.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({"type":"object","properties":{}}),
    }
}

pub async fn execute(ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
    let path = ctx.session_dir.join("plan_mode.flag");
    tokio::fs::create_dir_all(&ctx.session_dir).await?;
    tokio::fs::write(&path, "enabled").await?;
    Ok(ToolOutput {
        success: true,
        content: "plan mode enabled".to_string(),
        data: json!({"path": path}),
        truncated: false,
    })
}
