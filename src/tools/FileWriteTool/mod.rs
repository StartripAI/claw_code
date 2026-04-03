use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "write_file".to_string(),
        capability_id: "file_write".to_string(),
        alias_names: vec!["file_write".to_string()],
        description: "Write a text file in the workspace.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{"path":{"type":"string"},"content":{"type":"string"}},
            "required":["path","content"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let path = crate::tool_modules::shared::resolve_target_workspace_path(
        &ctx.workspace_root,
        input["path"]
            .as_str()
            .context("write_file.path is required")?,
    )?;
    let content = input["content"]
        .as_str()
        .context("write_file.content is required")?;
    if content.len() > crate::tool_modules::shared::MAX_WRITE_BYTES {
        bail!(
            "content exceeds max writable size of {} bytes",
            crate::tool_modules::shared::MAX_WRITE_BYTES
        );
    }
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&path, content).await?;
    Ok(ToolOutput {
        success: true,
        content: format!("wrote {}", path.display()),
        data: json!({"path": path, "bytes": content.len()}),
        truncated: false,
    })
}
