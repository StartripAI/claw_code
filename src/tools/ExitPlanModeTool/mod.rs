use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "ExitPlanMode".to_string(),
        capability_id: "plan_mode".to_string(),
        alias_names: vec!["exit_plan_mode".to_string()],
        description: "Disable session-local plan mode.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({"type":"object","properties":{}}),
    }
}

pub async fn execute(ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
    let path = ctx.session_dir.join("plan_mode.flag");
    if path.exists() {
        tokio::fs::remove_file(&path).await?;
    }
    Ok(ToolOutput {
        success: true,
        content: "plan mode disabled".to_string(),
        data: json!({"path": path}),
        truncated: false,
    })
}
