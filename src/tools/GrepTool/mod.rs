use anyhow::{Context, Result};
use globwalk::GlobWalkerBuilder;
use regex::RegexBuilder;
use serde_json::{Value, json};
use walkdir::WalkDir;

use crate::tool::{
    ImplementationStatus, PermissionMode, ToolContext, ToolOutput, ToolPermission, ToolSpec,
};

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: "grep_search".to_string(),
        capability_id: "file_grep".to_string(),
        alias_names: vec!["grep".to_string()],
        description: "Search file contents with a regex pattern.".to_string(),
        permission: ToolPermission::Read,
        required_mode: PermissionMode::ReadOnly,
        implementation_status: ImplementationStatus::Real,
        input_schema: json!({
            "type":"object",
            "properties":{
                "pattern":{"type":"string"},
                "path":{"type":"string"},
                "glob":{"type":"string"},
                "head_limit":{"type":"integer","minimum":1},
                "offset":{"type":"integer","minimum":0},
                "multiline":{"type":"boolean"},
                "-i":{"type":"boolean"}
            },
            "required":["pattern"]
        }),
    }
}

pub async fn execute(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let pattern = input["pattern"]
        .as_str()
        .context("grep_search.pattern is required")?;
    let search_root = input["path"]
        .as_str()
        .map(|path| {
            crate::tool_modules::shared::resolve_existing_workspace_path(&ctx.workspace_root, path)
        })
        .transpose()?
        .unwrap_or_else(|| ctx.workspace_root.clone());
    let file_glob = input["glob"].as_str().map(str::to_string);
    let limit = input["head_limit"].as_u64().unwrap_or(100) as usize;
    let offset = input["offset"].as_u64().unwrap_or(0) as usize;
    let multiline = input["multiline"].as_bool().unwrap_or(false);
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(input["-i"].as_bool().unwrap_or(false))
        .multi_line(multiline)
        .build()?;

    let file_paths = if let Some(file_glob) = file_glob {
        GlobWalkerBuilder::from_patterns(&search_root, &[&file_glob])
            .follow_links(false)
            .build()?
            .flatten()
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| entry.path().to_path_buf())
            .collect::<Vec<_>>()
    } else {
        WalkDir::new(&search_root)
            .into_iter()
            .flatten()
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| entry.path().to_path_buf())
            .collect::<Vec<_>>()
    };

    let mut hits = Vec::new();
    for path in file_paths {
        let Ok(metadata) = tokio::fs::metadata(&path).await else {
            continue;
        };
        if metadata.len() > crate::tool_modules::shared::MAX_TEXT_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = tokio::fs::read(&path).await else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let content = String::from_utf8_lossy(&bytes).to_string();
        if multiline {
            if regex.is_match(&content) {
                hits.push(path.display().to_string());
            }
        } else {
            for (line_number, line) in content.lines().enumerate() {
                if regex.is_match(line) {
                    hits.push(format!("{}:{}:{}", path.display(), line_number + 1, line));
                }
            }
        }
    }

    let selected = hits
        .into_iter()
        .skip(offset)
        .take(limit)
        .collect::<Vec<_>>();

    Ok(ToolOutput {
        success: true,
        content: selected.join("\n"),
        data: json!({"count": selected.len(), "offset": offset, "limit": limit}),
        truncated: false,
    })
}
