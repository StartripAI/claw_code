use anyhow::{Context, Result};
use globwalk::GlobWalkerBuilder;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "glob_search".to_string(),
        capability_id: "file_glob".to_string(),
        alias_names: vec!["glob".to_string()],
        description: "Find files by glob pattern.".to_string(),
        permission: ToolPermission::Read,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{"pattern":{"type":"string"},"path":{"type":"string"}},
            "required":["pattern"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let search_root = input["path"]
        .as_str()
        .map(|path| {
            crate::tool_modules::shared::resolve_existing_workspace_path(&ctx.workspace_root, path)
        })
        .transpose()?
        .unwrap_or_else(|| ctx.workspace_root.clone());
    let pattern = input["pattern"]
        .as_str()
        .context("glob_search.pattern is required")?;
    let mut matches = Vec::new();
    for entry in GlobWalkerBuilder::from_patterns(&search_root, &[pattern])
        .follow_links(false)
        .build()?
        .flatten()
    {
        if entry.file_type().is_file() {
            matches.push(entry.path().display().to_string());
        }
    }
    matches.sort();
    Ok(ToolOutput {
        success: true,
        content: matches.join("\n"),
        data: json!({"count": matches.len()}),
        truncated: false,
    })
}
