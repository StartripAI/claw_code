use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "EnterWorktree".to_string(),
        capability_id: "worktree_mode".to_string(),
        alias_names: vec!["enter_worktree".to_string()],
        description: "Enable session-local worktree mode.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({"type":"object","properties":{}}),
    }
}

pub async fn execute(ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
    let path = ctx.session_dir.join("worktree_mode.flag");
    tokio::fs::create_dir_all(&ctx.session_dir).await?;
    tokio::fs::write(&path, "enabled").await?;
    Ok(ToolOutput {
        success: true,
        content: "worktree mode enabled".to_string(),
        data: json!({"path": path}),
        truncated: false,
    })
}
