use anyhow::Result;
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "StructuredOutput".to_string(),
        capability_id: "structured_output".to_string(),
        alias_names: vec![
            "synthetic_output".to_string(),
            "structured_output".to_string(),
        ],
        description: "Return structured output in the requested format.".to_string(),
        permission: ToolPermission::Read,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({"type":"object","additionalProperties":true}),
    }
}

pub async fn execute(_ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let content = input["content"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| serde_json::to_string_pretty(&input).unwrap_or_default());
    Ok(ToolOutput {
        success: true,
        content,
        data: input,
        truncated: false,
    })
}
