use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "ToolSearch".to_string(),
        capability_id: "tool_search".to_string(),
        alias_names: vec!["tool_search".to_string()],
        description: "Search built-in tool definitions by name or description.".to_string(),
        permission: ToolPermission::Read,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{"query":{"type":"string"},"max_results":{"type":"integer","minimum":1}},
            "required":["query"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let query = input["query"]
        .as_str()
        .context("ToolSearch.query is required")?
        .to_ascii_lowercase();
    let max_results = input["max_results"].as_u64().unwrap_or(10) as usize;
    let mut hits = ctx
        .registered_tools
        .into_iter()
        .filter(|spec| {
            spec.name.to_ascii_lowercase().contains(&query)
                || spec
                    .alias_names
                    .iter()
                    .any(|alias| alias.to_ascii_lowercase().contains(&query))
                || spec.description.to_ascii_lowercase().contains(&query)
        })
        .collect::<Vec<_>>();
    hits.sort_by(|left, right| left.name.cmp(&right.name));
    hits.truncate(max_results.max(1));
    Ok(ToolOutput {
        success: true,
        content: serde_json::to_string_pretty(&hits)?,
        data: json!({"count": hits.len()}),
        truncated: false,
    })
}
