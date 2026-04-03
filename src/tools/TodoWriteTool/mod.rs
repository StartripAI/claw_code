use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "TodoWrite".to_string(),
        capability_id: "todo_write".to_string(),
        alias_names: vec!["todo_write".to_string()],
        description: "Update the structured task list for the current session.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Moderate,
        input_schema: json!({
            "type":"object",
            "properties":{"todos":{"type":"array","items":{"type":"object"}}},
            "required":["todos"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let todos = input["todos"]
        .as_array()
        .cloned()
        .context("TodoWrite.todos is required")?;
    crate::tool_modules::shared::save_json(&ctx.session_dir.join("todos.json"), &todos).await?;
    Ok(ToolOutput {
        success: true,
        content: serde_json::to_string_pretty(&todos)?,
        data: json!({"count": todos.len()}),
        truncated: false,
    })
}
