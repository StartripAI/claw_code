use anyhow::{Result, bail};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::path::{Component, Path, PathBuf};

use crate::tool::{PermissionMode, ToolOutput};

pub const MAX_TEXT_FILE_BYTES: u64 = 1_000_000;
pub const MAX_WRITE_BYTES: usize = 1_000_000;

pub fn normalize_public_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

pub fn enforce_permission(
    required: PermissionMode,
    active: PermissionMode,
    tool_name: &str,
) -> Result<()> {
    if active < required {
        bail!(
            "tool `{}` requires {} but current mode is {}",
            tool_name,
            required.as_str(),
            active.as_str()
        );
    }
    Ok(())
}

pub fn truncate_output(mut output: ToolOutput, max_chars: usize) -> ToolOutput {
    if output.content.chars().count() <= max_chars {
        return output;
    }

    output.content = output.content.chars().take(max_chars).collect::<String>();
    output.truncated = true;
    if let Value::Object(data) = &mut output.data {
        data.insert("truncated".to_string(), Value::Bool(true));
    }
    output
}

pub fn resolve_target_workspace_path(workspace_root: &Path, raw: &str) -> Result<PathBuf> {
    resolve_workspace_path(workspace_root, raw, false)
}

pub fn resolve_existing_workspace_path(workspace_root: &Path, raw: &str) -> Result<PathBuf> {
    resolve_workspace_path(workspace_root, raw, true)
}

pub async fn save_json<T>(path: &Path, value: &T) -> Result<()>
where
    T: Serialize + ?Sized,
{
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, serde_json::to_string_pretty(value)?).await?;
    Ok(())
}

pub async fn load_json_or_default<T>(path: &Path) -> Result<T>
where
    T: DeserializeOwned + Default,
{
    if !path.exists() {
        return Ok(T::default());
    }
    Ok(serde_json::from_str(
        &tokio::fs::read_to_string(path).await?,
    )?)
}

pub async fn load_toml_table(path: &Path) -> Result<Map<String, Value>> {
    if !path.exists() {
        return Ok(Map::new());
    }

    let body = tokio::fs::read_to_string(path).await?;
    let value = toml::from_str::<Value>(&body)?;
    Ok(match value {
        Value::Object(table) => table,
        _ => Map::new(),
    })
}

pub async fn save_toml_table(path: &Path, table: &Map<String, Value>) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, toml::to_string_pretty(&Value::Object(table.clone()))?).await?;
    Ok(())
}

fn resolve_workspace_path(
    workspace_root: &Path,
    raw: &str,
    require_existing: bool,
) -> Result<PathBuf> {
    let root = normalize_path(workspace_root);
    let raw_path = Path::new(raw);
    let candidate = if raw_path.is_absolute() {
        normalize_path(raw_path)
    } else {
        normalize_path(&root.join(raw_path))
    };

    if !candidate.starts_with(&root) {
        bail!("path escapes workspace: {}", candidate.display());
    }
    if require_existing && !candidate.exists() {
        bail!("path does not exist: {}", candidate.display());
    }
    Ok(candidate)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(segment) => normalized.push(segment),
        }
    }
    normalized
}
