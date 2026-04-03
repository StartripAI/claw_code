use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "read_file".to_string(),
        capability_id: "file_read".to_string(),
        alias_names: vec!["file_read".to_string()],
        description: "Read a text file from the workspace.".to_string(),
        permission: ToolPermission::Read,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{
                "path":{"type":"string"},
                "offset":{"type":"integer","minimum":0},
                "limit":{"type":"integer","minimum":1}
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
            .context("read_file.path is required")?,
    )?;
    let metadata = tokio::fs::metadata(&path).await?;
    if metadata.len() > crate::tool_modules::shared::MAX_TEXT_FILE_BYTES {
        bail!(
            "file exceeds max readable size of {} bytes",
            crate::tool_modules::shared::MAX_TEXT_FILE_BYTES
        );
    }
    let bytes = tokio::fs::read(&path).await?;
    if bytes.contains(&0) {
        bail!("binary file reads are not supported");
    }
    let content = String::from_utf8(bytes)?;
    let lines = content.lines().collect::<Vec<_>>();
    let offset = input["offset"].as_u64().unwrap_or(0) as usize;
    let limit = input["limit"].as_u64().unwrap_or(lines.len() as u64) as usize;
    let start = offset.min(lines.len());
    let end = start.saturating_add(limit).min(lines.len());
    Ok(ToolOutput {
        success: true,
        content: lines[start..end].join("\n"),
        data: json!({
            "path": path,
            "bytes": metadata.len(),
            "start_line": start + 1,
            "num_lines": end.saturating_sub(start),
            "total_lines": lines.len()
        }),
        truncated: false,
    })
}
