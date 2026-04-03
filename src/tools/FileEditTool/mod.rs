use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "edit_file".to_string(),
        capability_id: "file_edit".to_string(),
        alias_names: vec!["file_edit".to_string()],
        description: "Replace text in a workspace file.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{
                "path":{"type":"string"},
                "old_string":{"type":"string"},
                "new_string":{"type":"string"},
                "old":{"type":"string"},
                "new":{"type":"string"},
                "replace_all":{"type":"boolean"}
            },
            "required":["path"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let path = crate::tool_modules::shared::resolve_existing_workspace_path(
        &ctx.workspace_root,
        input["path"]
            .as_str()
            .context("edit_file.path is required")?,
    )?;
    let old = input["old_string"]
        .as_str()
        .or_else(|| input["old"].as_str())
        .context("edit_file.old_string is required")?;
    let new = input["new_string"]
        .as_str()
        .or_else(|| input["new"].as_str())
        .context("edit_file.new_string is required")?;
    if old == new {
        bail!("old and new values must differ");
    }

    let metadata = tokio::fs::metadata(&path).await?;
    if metadata.len() > crate::tool_modules::shared::MAX_TEXT_FILE_BYTES {
        bail!(
            "file exceeds max editable size of {} bytes",
            crate::tool_modules::shared::MAX_TEXT_FILE_BYTES
        );
    }
    let bytes = tokio::fs::read(&path).await?;
    if bytes.contains(&0) {
        bail!("binary file edits are not supported");
    }

    let content = String::from_utf8(bytes)?;
    if !content.contains(old) {
        bail!("target string not found");
    }

    let replace_all = input["replace_all"].as_bool().unwrap_or(false);
    let updated = if replace_all {
        content.replace(old, new)
    } else {
        content.replacen(old, new, 1)
    };
    if updated.len() > crate::tool_modules::shared::MAX_WRITE_BYTES {
        bail!(
            "updated content exceeds max writable size of {} bytes",
            crate::tool_modules::shared::MAX_WRITE_BYTES
        );
    }
    tokio::fs::write(&path, &updated).await?;
    Ok(ToolOutput {
        success: true,
        content: format!("edited {}", path.display()),
        data: json!({"path": path, "replace_all": replace_all}),
        truncated: false,
    })
}
