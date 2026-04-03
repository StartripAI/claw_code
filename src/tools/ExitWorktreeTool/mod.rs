use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "ExitWorktree".to_string(),
        capability_id: "worktree_mode".to_string(),
        alias_names: vec!["exit_worktree".to_string()],
        description: "Disable session-local worktree mode.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({"type":"object","properties":{}}),
    }
}

pub async fn execute(ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
    let path = ctx.session_dir.join("worktree_mode.flag");
    if path.exists() {
        tokio::fs::remove_file(&path).await?;
    }
    Ok(ToolOutput {
        success: true,
        content: "worktree mode disabled".to_string(),
        data: json!({"path": path}),
        truncated: false,
    })
}
