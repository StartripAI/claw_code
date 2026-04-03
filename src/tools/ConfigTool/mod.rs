use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "Config".to_string(),
        capability_id: "config".to_string(),
        alias_names: vec!["config".to_string()],
        description: "Get or set local clawcode settings.".to_string(),
        permission: ToolPermission::Write,
        required_mode: PermissionMode::WorkspaceWrite,
        implementation_status: ImplementationStatus::Moderate,
        input_schema: json!({
            "type":"object",
            "properties":{
                "setting":{"type":"string"},
                "value":{"type":["string","boolean","number"]}
            },
            "required":["setting"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let setting = input["setting"]
        .as_str()
        .context("Config.setting is required")?;
    let mut table = crate::tool_modules::shared::load_toml_table(&ctx.config_path).await?;

    if input.get("value").is_none() || input["value"].is_null() {
        let value = table.get(setting).cloned().unwrap_or(Value::Null);
        return Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&value)?,
            data: json!({"setting": setting}),
            truncated: false,
        });
    }

    let value = input["value"].clone();
    table.insert(setting.to_string(), value.clone());
    crate::tool_modules::shared::save_toml_table(&ctx.config_path, &table).await?;
    Ok(ToolOutput {
        success: true,
        content: format!("updated {}", setting),
        data: json!({"setting": setting, "value": value}),
        truncated: false,
    })
}
