use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use globwalk::GlobWalkerBuilder;
use lsp::WorkspaceIndexer;
use regex::RegexBuilder;
use schemars::JsonSchema;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::{Duration, timeout};
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    #[serde(alias = "read_only")]
    ReadOnly,
    #[serde(alias = "workspace_write", alias = "default")]
    WorkspaceWrite,
    #[serde(alias = "danger_full_access")]
    DangerFullAccess,
}

impl PermissionMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::WorkspaceWrite => "workspace-write",
            Self::DangerFullAccess => "danger-full-access",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImplementationStatus {
    Real,
    Moderate,
    Stub,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolPermission {
    Read,
    Write,
    Shell,
    Network,
    Orchestration,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ToolSpec {
    pub name: String,
    pub capability_id: String,
    #[serde(default)]
    pub alias_names: Vec<String>,
    pub description: String,
    pub permission: ToolPermission,
    pub required_mode: PermissionMode,
    pub implementation_status: ImplementationStatus,
    #[serde(default)]
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutput {
    pub success: bool,
    pub content: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub cwd: PathBuf,
    pub workspace_root: PathBuf,
    pub session_dir: PathBuf,
    pub config_path: PathBuf,
    pub permission_mode: PermissionMode,
    pub max_output_chars: usize,
    pub registered_tools: Vec<ToolSpec>,
}

const MAX_TEXT_FILE_BYTES: u64 = 1_000_000;
const MAX_WRITE_BYTES: usize = 1_000_000;

#[async_trait]
pub trait ToolExecutor: Send + Sync {
    fn spec(&self) -> ToolSpec;
    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput>;
}

#[derive(Clone, Default)]
pub struct ToolRegistry {
    executors: HashMap<String, Arc<dyn ToolExecutor>>,
    specs: HashMap<String, ToolSpec>,
    aliases: HashMap<String, String>,
}

impl ToolRegistry {
    pub fn built_in() -> Self {
        let mut registry = Self::default();
        registry.register(BashTool);
        registry.register(ReadFileTool);
        registry.register(WriteFileTool);
        registry.register(EditFileTool);
        registry.register(GlobSearchTool);
        registry.register(GrepSearchTool);
        registry.register(WebFetchTool);
        registry.register(WebSearchTool);
        registry.register(TodoWriteTool);
        registry.register(SkillTool);
        registry.register(AgentTool);
        registry.register(ToolSearchTool);
        registry.register(NotebookEditTool);
        registry.register(SleepTool);
        registry.register(SendUserMessageTool);
        registry.register(ConfigTool);
        registry.register(EnterPlanModeTool);
        registry.register(ExitPlanModeTool);
        registry.register(EnterWorktreeTool);
        registry.register(ExitWorktreeTool);
        registry.register(StructuredOutputTool);
        registry.register(ReplTool);
        registry.register(PowerShellTool);
        registry.register(AskUserQuestionTool);
        registry.register(TaskCreateTool);
        registry.register(TaskGetTool);
        registry.register(TaskListTool);
        registry.register(TaskUpdateTool);
        registry.register(TaskStopTool);
        registry.register(TaskOutputTool);
        registry.register(TeamCreateTool);
        registry.register(TeamDeleteTool);
        registry.register(CronCreateTool);
        registry.register(CronDeleteTool);
        registry.register(CronListTool);
        registry.register(LspTool);
        registry.register(ListMcpResourcesTool);
        registry.register(ReadMcpResourceTool);
        registry.register(McpAuthTool);
        registry.register(McpTool);
        registry.register(RemoteTriggerTool);
        registry.register(TestingPermissionTool);
        registry
    }

    pub fn register<T>(&mut self, tool: T)
    where
        T: ToolExecutor + 'static,
    {
        let spec = tool.spec();
        let canonical = spec.name.clone();
        self.aliases
            .insert(normalize_public_name(&canonical), canonical.clone());
        for alias in &spec.alias_names {
            self.aliases
                .insert(normalize_public_name(alias), canonical.clone());
        }
        self.executors.insert(canonical.clone(), Arc::new(tool));
        self.specs.insert(canonical, spec);
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.specs.values().cloned().collect::<Vec<_>>();
        specs.sort_by(|left, right| left.name.cmp(&right.name));
        specs
    }

    pub fn public_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for spec in self.specs() {
            names.push(spec.name.clone());
            names.extend(spec.alias_names);
        }
        names.sort();
        names.dedup();
        names
    }

    pub fn find_spec(&self, name: &str) -> Option<ToolSpec> {
        let canonical = self
            .aliases
            .get(&normalize_public_name(name))
            .map(String::as_str)
            .unwrap_or(name);
        self.specs.get(canonical).cloned()
    }

    pub async fn execute(&self, name: &str, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let canonical = self
            .aliases
            .get(&normalize_public_name(name))
            .cloned()
            .with_context(|| format!("unknown tool `{name}`"))?;
        let spec = self
            .specs
            .get(&canonical)
            .with_context(|| format!("missing tool spec `{canonical}`"))?;
        enforce_permission(spec.required_mode, ctx.permission_mode, &canonical)?;
        let tool = self
            .executors
            .get(&canonical)
            .with_context(|| format!("missing executor `{canonical}`"))?;
        let mut output = tool.execute(ctx.clone(), input).await?;
        if output.content.chars().count() > ctx.max_output_chars {
            output.content = truncate_string(&output.content, ctx.max_output_chars);
            output.truncated = true;
            if let Value::Object(data) = &mut output.data {
                data.insert("truncated".to_string(), Value::Bool(true));
            }
        }
        Ok(output)
    }

    pub fn search(&self, query: &str, max_results: usize) -> Vec<ToolSpec> {
        let query = query.to_ascii_lowercase();
        let mut matches = self
            .specs()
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
        matches.truncate(max_results.max(1));
        matches
    }
}

#[async_trait]
pub trait ToolDispatch: Send + Sync {
    fn tool_specs(&self) -> Vec<ToolSpec>;
    fn find_tool_spec(&self, name: &str) -> Option<ToolSpec>;
    async fn dispatch(&self, name: &str, ctx: ToolContext, input: Value) -> Result<ToolOutput>;
}

#[async_trait]
impl ToolDispatch for ToolRegistry {
    fn tool_specs(&self) -> Vec<ToolSpec> {
        self.specs()
    }

    fn find_tool_spec(&self, name: &str) -> Option<ToolSpec> {
        self.find_spec(name)
    }

    async fn dispatch(&self, name: &str, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        self.execute(name, ctx, input).await
    }
}

pub fn built_in_specs() -> Vec<ToolSpec> {
    ToolRegistry::built_in().specs()
}

pub fn built_in_public_names() -> Vec<String> {
    ToolRegistry::built_in().public_names()
}

pub fn normalize_public_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

struct BashTool;
struct ReadFileTool;
struct WriteFileTool;
struct EditFileTool;
struct GlobSearchTool;
struct GrepSearchTool;
struct WebFetchTool;
struct WebSearchTool;
struct TodoWriteTool;
struct SkillTool;
struct AgentTool;
struct ToolSearchTool;
struct NotebookEditTool;
struct SleepTool;
struct SendUserMessageTool;
struct ConfigTool;
struct EnterPlanModeTool;
struct ExitPlanModeTool;
struct EnterWorktreeTool;
struct ExitWorktreeTool;
struct StructuredOutputTool;
struct ReplTool;
struct PowerShellTool;
struct AskUserQuestionTool;
struct TaskCreateTool;
struct TaskGetTool;
struct TaskListTool;
struct TaskUpdateTool;
struct TaskStopTool;
struct TaskOutputTool;
struct TeamCreateTool;
struct TeamDeleteTool;
struct CronCreateTool;
struct CronDeleteTool;
struct CronListTool;
struct LspTool;
struct ListMcpResourcesTool;
struct ReadMcpResourceTool;
struct McpAuthTool;
struct McpTool;
struct RemoteTriggerTool;
struct TestingPermissionTool;

#[async_trait]
impl ToolExecutor for BashTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "bash".to_string(),
            capability_id: "shell_exec".to_string(),
            alias_names: vec!["shell".to_string()],
            description: "Execute a shell command in the workspace.".to_string(),
            permission: ToolPermission::Shell,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "command":{"type":"string"},
                    "timeout":{"type":"integer","minimum":1},
                    "timeout_ms":{"type":"integer","minimum":1},
                    "run_in_background":{"type":"boolean"},
                    "description":{"type":"string"}
                },
                "required":["command"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let command = input["command"]
            .as_str()
            .context("bash.command is required")?;
        let assessment = assess_shell_command(command, &ctx.workspace_root)?;
        enforce_permission(assessment.required_mode, ctx.permission_mode, "bash")?;
        let timeout_ms = input["timeout_ms"]
            .as_u64()
            .or_else(|| input["timeout"].as_u64())
            .unwrap_or(30_000);
        if input["run_in_background"].as_bool().unwrap_or(false) {
            let child = Command::new("bash")
                .arg("-lc")
                .arg(command)
                .current_dir(&ctx.cwd)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()?;
            return Ok(ToolOutput {
                success: true,
                content: format!(
                    "background task started: {}",
                    child.id().unwrap_or_default()
                ),
                data: json!({
                    "background_task_id": child.id(),
                    "timeout_ms": timeout_ms,
                    "command_semantics": assessment.semantics,
                    "required_mode": assessment.required_mode.as_str(),
                    "warnings": assessment.warnings,
                }),
                truncated: false,
            });
        }

        let mut process = Command::new("bash");
        process.arg("-lc").arg(command).current_dir(&ctx.cwd);
        let output = timeout(Duration::from_millis(timeout_ms), process.output()).await;
        match output {
            Ok(result) => {
                let output = result?;
                let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
                Ok(ToolOutput {
                    success: output.status.success(),
                    content: format!(
                        "status: {}\nstdout:\n{}\nstderr:\n{}",
                        output.status, stdout, stderr
                    ),
                    data: json!({
                        "code": output.status.code(),
                        "timeout_ms": timeout_ms,
                        "destructive_command": assessment.destructive,
                        "command_semantics": assessment.semantics,
                        "required_mode": assessment.required_mode.as_str(),
                        "warnings": assessment.warnings,
                    }),
                    truncated: false,
                })
            }
            Err(_) => Ok(ToolOutput {
                success: false,
                content: format!("command timed out after {} ms", timeout_ms),
                data: json!({"timeout_ms": timeout_ms, "timed_out": true}),
                truncated: false,
            }),
        }
    }
}

#[async_trait]
impl ToolExecutor for PowerShellTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "PowerShell".to_string(),
            capability_id: "powershell_exec".to_string(),
            alias_names: vec!["powershell".to_string()],
            description: "Execute a PowerShell command with optional timeout.".to_string(),
            permission: ToolPermission::Shell,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "command":{"type":"string"},
                    "timeout":{"type":"integer","minimum":1}
                },
                "required":["command"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let binary = which_shell(&["pwsh", "powershell"]).context("no PowerShell binary found")?;
        let command = input["command"]
            .as_str()
            .context("PowerShell.command is required")?;
        let assessment = assess_shell_command(command, &ctx.workspace_root)?;
        enforce_permission(assessment.required_mode, ctx.permission_mode, "PowerShell")?;
        let timeout_ms = input["timeout"].as_u64().unwrap_or(30_000);
        let mut process = Command::new(binary);
        process
            .arg("-NoProfile")
            .arg("-Command")
            .arg(command)
            .current_dir(&ctx.cwd);
        let output = timeout(Duration::from_millis(timeout_ms), process.output()).await;
        match output {
            Ok(result) => {
                let output = result?;
                Ok(ToolOutput {
                    success: output.status.success(),
                    content: format!(
                        "status: {}\nstdout:\n{}\nstderr:\n{}",
                        output.status,
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr),
                    ),
                    data: json!({
                        "code": output.status.code(),
                        "timeout_ms": timeout_ms,
                        "command_semantics": assessment.semantics,
                        "required_mode": assessment.required_mode.as_str(),
                        "warnings": assessment.warnings,
                    }),
                    truncated: false,
                })
            }
            Err(_) => Ok(ToolOutput {
                success: false,
                content: format!("command timed out after {} ms", timeout_ms),
                data: json!({"timeout_ms": timeout_ms, "timed_out": true}),
                truncated: false,
            }),
        }
    }
}

#[async_trait]
impl ToolExecutor for ReadFileTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let path = resolve_existing_workspace_path(
            &ctx.workspace_root,
            input["path"]
                .as_str()
                .context("read_file.path is required")?,
        )?;
        let metadata = tokio::fs::metadata(&path).await?;
        if metadata.len() > MAX_TEXT_FILE_BYTES {
            bail!(
                "file exceeds max readable size of {} bytes",
                MAX_TEXT_FILE_BYTES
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
        let selected = lines[start..end].join("\n");
        Ok(ToolOutput {
            success: true,
            content: selected,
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
}

#[async_trait]
impl ToolExecutor for WriteFileTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let path = resolve_target_workspace_path(
            &ctx.workspace_root,
            input["path"]
                .as_str()
                .context("write_file.path is required")?,
        )?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let content = input["content"]
            .as_str()
            .context("write_file.content is required")?;
        if content.len() > MAX_WRITE_BYTES {
            bail!(
                "content exceeds max writable size of {} bytes",
                MAX_WRITE_BYTES
            );
        }
        tokio::fs::write(&path, content).await?;
        Ok(ToolOutput {
            success: true,
            content: format!("wrote {}", path.display()),
            data: json!({"path": path, "bytes": content.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for EditFileTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let path = resolve_existing_workspace_path(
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
        let replace_all = input["replace_all"].as_bool().unwrap_or(false);
        let metadata = tokio::fs::metadata(&path).await?;
        if metadata.len() > MAX_TEXT_FILE_BYTES {
            bail!(
                "file exceeds max editable size of {} bytes",
                MAX_TEXT_FILE_BYTES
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
        let updated = if replace_all {
            content.replace(old, new)
        } else {
            content.replacen(old, new, 1)
        };
        if updated.len() > MAX_WRITE_BYTES {
            bail!(
                "updated content exceeds max writable size of {} bytes",
                MAX_WRITE_BYTES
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
}

#[async_trait]
impl ToolExecutor for GlobSearchTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let search_root = input["path"]
            .as_str()
            .map(|path| resolve_existing_workspace_path(&ctx.workspace_root, path))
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
}

#[async_trait]
impl ToolExecutor for GrepSearchTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let pattern = input["pattern"]
            .as_str()
            .context("grep_search.pattern is required")?;
        let search_root = input["path"]
            .as_str()
            .map(|path| resolve_existing_workspace_path(&ctx.workspace_root, path))
            .transpose()?
            .unwrap_or_else(|| ctx.workspace_root.clone());
        let file_glob = input["glob"].as_str().map(str::to_string);
        let limit = input["head_limit"].as_u64().unwrap_or(100) as usize;
        let offset = input["offset"].as_u64().unwrap_or(0) as usize;
        let regex = RegexBuilder::new(pattern)
            .case_insensitive(input["-i"].as_bool().unwrap_or(false))
            .multi_line(input["multiline"].as_bool().unwrap_or(false))
            .build()?;

        let mut hits = Vec::new();
        for entry in WalkDir::new(&search_root)
            .into_iter()
            .flatten()
            .filter(|entry| entry.file_type().is_file())
        {
            let path = entry.path();
            if let Some(glob) = &file_glob {
                let path_text = path.display().to_string();
                if !path_text.contains(glob) {
                    continue;
                }
            }
            let Ok(content) = std::fs::read_to_string(path) else {
                continue;
            };
            for (line_number, line) in content.lines().enumerate() {
                if regex.is_match(line) {
                    hits.push(format!("{}:{}:{}", path.display(), line_number + 1, line));
                }
            }
        }
        let total = hits.len();
        let selected = hits
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect::<Vec<_>>();
        Ok(ToolOutput {
            success: true,
            content: selected.join("\n"),
            data: json!({"count": selected.len(), "total_matches": total, "offset": offset, "limit": limit}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for WebFetchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "WebFetch".to_string(),
            capability_id: "web_fetch".to_string(),
            alias_names: vec!["web_fetch".to_string()],
            description: "Fetch a URL and extract readable text.".to_string(),
            permission: ToolPermission::Network,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"url":{"type":"string"},"prompt":{"type":"string"}},
                "required":["url"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let url = input["url"].as_str().context("WebFetch.url is required")?;
        let body = reqwest::Client::new().get(url).send().await?.text().await?;
        let text = html_to_text(&body);
        let prompt_prefix = input["prompt"]
            .as_str()
            .map(|prompt| format!("prompt: {prompt}\n\n"));
        let content = format!("{}{}", prompt_prefix.unwrap_or_default(), text);
        Ok(truncated_output(
            &content,
            ctx.max_output_chars,
            json!({"url": url}),
        ))
    }
}

#[async_trait]
impl ToolExecutor for WebSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "WebSearch".to_string(),
            capability_id: "web_search".to_string(),
            alias_names: vec!["web_search".to_string()],
            description: "Search the web and return cited results.".to_string(),
            permission: ToolPermission::Network,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "query":{"type":"string"},
                    "allowed_domains":{"type":"array","items":{"type":"string"}},
                    "blocked_domains":{"type":"array","items":{"type":"string"}}
                },
                "required":["query"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let query = input["query"]
            .as_str()
            .context("WebSearch.query is required")?;
        let allowed_domains = input["allowed_domains"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect::<Vec<_>>();
        let blocked_domains = input["blocked_domains"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect::<Vec<_>>();
        let url = format!(
            "https://duckduckgo.com/html/?q={}",
            urlencoding::encode(query)
        );
        let body = reqwest::Client::new().get(url).send().await?.text().await?;
        let document = Html::parse_document(&body);
        let selector = Selector::parse("a").expect("valid selector");
        let mut hits = Vec::new();
        for element in document.select(&selector) {
            let title = element
                .text()
                .collect::<Vec<_>>()
                .join("")
                .trim()
                .to_string();
            let Some(link) = element.value().attr("href") else {
                continue;
            };
            if title.is_empty() || !link.starts_with("http") {
                continue;
            }
            let host = reqwest::Url::parse(link)
                .ok()
                .and_then(|value| value.host_str().map(str::to_string))
                .unwrap_or_default();
            if !allowed_domains.is_empty()
                && !allowed_domains.iter().any(|domain| host.contains(domain))
            {
                continue;
            }
            if blocked_domains.iter().any(|domain| host.contains(domain)) {
                continue;
            }
            hits.push(json!({"title": title, "url": link, "host": host}));
            if hits.len() >= 10 {
                break;
            }
        }
        Ok(truncated_output(
            &serde_json::to_string_pretty(&hits)?,
            ctx.max_output_chars,
            json!({"count": hits.len(), "query": query}),
        ))
    }
}

#[async_trait]
impl ToolExecutor for TodoWriteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TodoWrite".to_string(),
            capability_id: "todo_write".to_string(),
            alias_names: vec!["todo_write".to_string()],
            description: "Update the structured task list for the current session.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"todos":{"type":"array","items":{"type":"object"}}},
                "required":["todos"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let todos = input["todos"]
            .as_array()
            .cloned()
            .context("TodoWrite.todos is required")?;
        save_json(&ctx.session_dir.join("todos.json"), &todos).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&todos)?,
            data: json!({"count": todos.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for SkillTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "Skill".to_string(),
            capability_id: "skill".to_string(),
            alias_names: vec!["skill".to_string()],
            description: "Load or list local skill definitions.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"skill":{"type":"string"},"args":{"type":"string"}}
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let roots = skill_roots(&ctx.workspace_root);
        let skill = input["skill"].as_str();
        let mut matches = Vec::new();
        for root in roots {
            if !root.exists() {
                continue;
            }
            for entry in WalkDir::new(root)
                .into_iter()
                .flatten()
                .filter(|entry| entry.file_name() == "SKILL.md")
            {
                let path = entry.path().to_path_buf();
                if let Some(name) = skill {
                    let Some(parent_name) = path
                        .parent()
                        .and_then(Path::file_name)
                        .and_then(|value| value.to_str())
                    else {
                        continue;
                    };
                    if normalize_public_name(parent_name) != normalize_public_name(name) {
                        continue;
                    }
                    let content = tokio::fs::read_to_string(&path).await?;
                    return Ok(ToolOutput {
                        success: true,
                        content,
                        data: json!({"path": path}),
                        truncated: false,
                    });
                }
                matches.push(path.display().to_string());
            }
        }
        Ok(ToolOutput {
            success: true,
            content: matches.join("\n"),
            data: json!({"count": matches.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for AgentTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "Agent".to_string(),
            capability_id: "agent".to_string(),
            alias_names: vec!["agent".to_string()],
            description: "Persist a delegated agent task handoff.".to_string(),
            permission: ToolPermission::Orchestration,
            required_mode: PermissionMode::DangerFullAccess,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "description":{"type":"string"},
                    "prompt":{"type":"string"},
                    "subagent_type":{"type":"string"},
                    "name":{"type":"string"},
                    "model":{"type":"string"}
                },
                "required":["description","prompt"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let mut agents: Vec<Value> =
            load_json_or_default(&ctx.session_dir.join("agents.json")).await?;
        let record = json!({
            "id": Uuid::new_v4().to_string(),
            "created_at": Utc::now(),
            "description": input["description"],
            "prompt": input["prompt"],
            "subagent_type": input["subagent_type"],
            "name": input["name"],
            "model": input["model"]
        });
        agents.push(record.clone());
        save_json(&ctx.session_dir.join("agents.json"), &agents).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&record)?,
            data: json!({"id": record["id"]}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for ToolSearchTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let query = input["query"]
            .as_str()
            .context("ToolSearch.query is required")?;
        let max_results = input["max_results"].as_u64().unwrap_or(10) as usize;
        let query = query.to_ascii_lowercase();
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
}

#[async_trait]
impl ToolExecutor for NotebookEditTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "NotebookEdit".to_string(),
            capability_id: "notebook_edit".to_string(),
            alias_names: vec!["notebook_edit".to_string()],
            description: "Replace, insert, or delete a cell in a Jupyter notebook.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "notebook_path":{"type":"string"},
                    "cell_id":{"type":"string"},
                    "new_source":{"type":"string"},
                    "cell_type":{"type":"string"},
                    "edit_mode":{"type":"string"}
                },
                "required":["notebook_path"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let path = resolve_existing_workspace_path(
            &ctx.workspace_root,
            input["notebook_path"]
                .as_str()
                .context("NotebookEdit.notebook_path is required")?,
        )?;
        let mut notebook: Value = serde_json::from_str(&tokio::fs::read_to_string(&path).await?)?;
        let cells = notebook["cells"]
            .as_array_mut()
            .context("notebook missing cells array")?;
        let edit_mode = input["edit_mode"].as_str().unwrap_or("replace");
        match edit_mode {
            "delete" => {
                let cell_id = input["cell_id"]
                    .as_str()
                    .context("NotebookEdit.cell_id is required for delete")?;
                let before = cells.len();
                cells.retain(|cell| cell["id"].as_str().unwrap_or_default() != cell_id);
                if before == cells.len() {
                    bail!("cell `{cell_id}` not found");
                }
            }
            "insert" => {
                let cell_type = input["cell_type"].as_str().unwrap_or("code");
                let new_source = input["new_source"].as_str().unwrap_or_default();
                cells.push(json!({
                    "cell_type": cell_type,
                    "metadata": {},
                    "source": [format!("{new_source}\n")],
                    "id": Uuid::new_v4().to_string()
                }));
            }
            _ => {
                let cell_id = input["cell_id"]
                    .as_str()
                    .context("NotebookEdit.cell_id is required for replace")?;
                let new_source = input["new_source"]
                    .as_str()
                    .context("NotebookEdit.new_source is required for replace")?;
                let target = cells
                    .iter_mut()
                    .find(|cell| cell["id"].as_str().unwrap_or_default() == cell_id)
                    .with_context(|| format!("cell `{cell_id}` not found"))?;
                target["source"] = json!([format!("{new_source}\n")]);
                if let Some(cell_type) = input["cell_type"].as_str() {
                    target["cell_type"] = Value::String(cell_type.to_string());
                }
            }
        }
        tokio::fs::write(&path, serde_json::to_string_pretty(&notebook)?).await?;
        Ok(ToolOutput {
            success: true,
            content: format!("updated {}", path.display()),
            data: json!({"path": path, "edit_mode": edit_mode}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for SleepTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "Sleep".to_string(),
            capability_id: "sleep".to_string(),
            alias_names: vec!["sleep".to_string()],
            description: "Wait for a specified duration without a shell subprocess.".to_string(),
            permission: ToolPermission::Orchestration,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"duration_ms":{"type":"integer","minimum":0},"millis":{"type":"integer","minimum":0}}
            }),
        }
    }

    async fn execute(&self, _ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let duration_ms = input["duration_ms"]
            .as_u64()
            .or_else(|| input["millis"].as_u64())
            .unwrap_or(0);
        tokio::time::sleep(Duration::from_millis(duration_ms)).await;
        Ok(ToolOutput {
            success: true,
            content: format!("slept {}ms", duration_ms),
            data: json!({"duration_ms": duration_ms}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for SendUserMessageTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "SendUserMessage".to_string(),
            capability_id: "send_user_message".to_string(),
            alias_names: vec![
                "Brief".to_string(),
                "brief".to_string(),
                "SendMessage".to_string(),
                "send_message".to_string(),
                "send_user_message".to_string(),
            ],
            description: "Return a user-facing message payload.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "message":{"type":"string"},
                    "attachments":{"type":"array","items":{"type":"string"}},
                    "status":{"type":"string"}
                },
                "required":["message"]
            }),
        }
    }

    async fn execute(&self, _ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        Ok(ToolOutput {
            success: true,
            content: input["message"]
                .as_str()
                .context("SendUserMessage.message is required")?
                .to_string(),
            data: json!({
                "attachments": input["attachments"],
                "status": input["status"].as_str().unwrap_or("normal")
            }),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for ConfigTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "Config".to_string(),
            capability_id: "config".to_string(),
            alias_names: vec!["config".to_string()],
            description: "Get or set local clawcode settings.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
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

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let setting = input["setting"]
            .as_str()
            .context("Config.setting is required")?;
        let mut table = load_toml_table(&ctx.config_path).await?;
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
        save_toml_table(&ctx.config_path, &table).await?;
        Ok(ToolOutput {
            success: true,
            content: format!("updated {}", setting),
            data: json!({"setting": setting, "value": value}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for EnterPlanModeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "EnterPlanMode".to_string(),
            capability_id: "plan_mode".to_string(),
            alias_names: vec!["enter_plan_mode".to_string()],
            description: "Enable session-local plan mode.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let path = ctx.session_dir.join("plan_mode.flag");
        tokio::fs::create_dir_all(&ctx.session_dir).await?;
        tokio::fs::write(&path, "enabled").await?;
        Ok(ToolOutput {
            success: true,
            content: "plan mode enabled".to_string(),
            data: json!({"path": path}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for ExitPlanModeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "ExitPlanMode".to_string(),
            capability_id: "plan_mode".to_string(),
            alias_names: vec!["exit_plan_mode".to_string()],
            description: "Disable session-local plan mode.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let path = ctx.session_dir.join("plan_mode.flag");
        if path.exists() {
            tokio::fs::remove_file(&path).await?;
        }
        Ok(ToolOutput {
            success: true,
            content: "plan mode disabled".to_string(),
            data: json!({"path": path}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for EnterWorktreeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "EnterWorktree".to_string(),
            capability_id: "worktree_mode".to_string(),
            alias_names: vec!["enter_worktree".to_string()],
            description: "Enable session-local worktree mode.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let path = ctx.session_dir.join("worktree_mode.flag");
        tokio::fs::create_dir_all(&ctx.session_dir).await?;
        tokio::fs::write(&path, "enabled").await?;
        Ok(ToolOutput {
            success: true,
            content: "worktree mode enabled".to_string(),
            data: json!({"path": path}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for ExitWorktreeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "ExitWorktree".to_string(),
            capability_id: "worktree_mode".to_string(),
            alias_names: vec!["exit_worktree".to_string()],
            description: "Disable session-local worktree mode.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let path = ctx.session_dir.join("worktree_mode.flag");
        if path.exists() {
            tokio::fs::remove_file(&path).await?;
        }
        Ok(ToolOutput {
            success: true,
            content: "worktree mode disabled".to_string(),
            data: json!({"path": path}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for StructuredOutputTool {
    fn spec(&self) -> ToolSpec {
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

    async fn execute(&self, _ctx: ToolContext, input: Value) -> Result<ToolOutput> {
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
}

#[async_trait]
impl ToolExecutor for ReplTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "REPL".to_string(),
            capability_id: "repl".to_string(),
            alias_names: vec!["repl".to_string()],
            description: "Execute code in a REPL-like subprocess.".to_string(),
            permission: ToolPermission::Shell,
            required_mode: PermissionMode::DangerFullAccess,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "code":{"type":"string"},
                    "language":{"type":"string"},
                    "timeout_ms":{"type":"integer","minimum":1}
                },
                "required":["code","language"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let code = input["code"].as_str().context("REPL.code is required")?;
        let language = input["language"]
            .as_str()
            .context("REPL.language is required")?;
        let timeout_ms = input["timeout_ms"].as_u64().unwrap_or(15_000);
        let (binary, args) = repl_command(language, code)?;
        let mut process = Command::new(binary);
        process.args(args).current_dir(&ctx.cwd);
        let output = timeout(Duration::from_millis(timeout_ms), process.output()).await;
        match output {
            Ok(result) => {
                let output = result?;
                Ok(ToolOutput {
                    success: output.status.success(),
                    content: format!(
                        "stdout:\n{}\nstderr:\n{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr),
                    ),
                    data: json!({"code": output.status.code(), "language": language}),
                    truncated: false,
                })
            }
            Err(_) => Ok(ToolOutput {
                success: false,
                content: format!("repl timed out after {} ms", timeout_ms),
                data: json!({"timed_out": true, "timeout_ms": timeout_ms}),
                truncated: false,
            }),
        }
    }
}

#[async_trait]
impl ToolExecutor for AskUserQuestionTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "AskUserQuestion".to_string(),
            capability_id: "ask_user_question".to_string(),
            alias_names: vec!["ask_user_question".to_string()],
            description: "Record a user question request for later handling.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"question":{"type":"string"},"options":{"type":"array","items":{"type":"string"}}},
                "required":["question"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let question = input["question"]
            .as_str()
            .context("AskUserQuestion.question is required")?;
        append_jsonl(
            &ctx.session_dir.join("question_requests.jsonl"),
            &json!({
                "created_at": Utc::now(),
                "question": question,
                "options": input["options"]
            }),
        )
        .await?;
        Ok(ToolOutput {
            success: false,
            content: "interactive user questioning is not wired in this build yet".to_string(),
            data: json!({"stub": true, "question": question}),
            truncated: false,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskRecord {
    id: String,
    title: String,
    status: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    output: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[async_trait]
impl ToolExecutor for TaskCreateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TaskCreate".to_string(),
            capability_id: "task_registry".to_string(),
            alias_names: vec!["task_create".to_string()],
            description: "Create a local background task record.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::DangerFullAccess,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"prompt":{"type":"string"},"description":{"type":"string"},"title":{"type":"string"}},
                "required":["prompt"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let prompt = input["prompt"]
            .as_str()
            .context("TaskCreate.prompt is required")?;
        let title = input["title"]
            .as_str()
            .or_else(|| input["description"].as_str())
            .unwrap_or(prompt);
        let mut tasks: Vec<TaskRecord> =
            load_json_or_default(&ctx.session_dir.join("tasks.json")).await?;
        let now = Utc::now();
        let task = TaskRecord {
            id: Uuid::new_v4().to_string(),
            title: title.to_string(),
            status: "pending".to_string(),
            notes: Some(prompt.to_string()),
            output: None,
            created_at: now,
            updated_at: now,
        };
        tasks.push(task.clone());
        save_json(&ctx.session_dir.join("tasks.json"), &tasks).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&task)?,
            data: json!({"task_id": task.id}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for TaskGetTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TaskGet".to_string(),
            capability_id: "task_registry".to_string(),
            alias_names: vec!["task_get".to_string()],
            description: "Get the status and details of a task by id.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"task_id":{"type":"string"},"id":{"type":"string"}},
                "required":["task_id"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let task = find_task(
            &ctx.session_dir.join("tasks.json"),
            input["task_id"].as_str().or_else(|| input["id"].as_str()),
        )
        .await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&task)?,
            data: json!({"status": task.status}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for TaskListTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TaskList".to_string(),
            capability_id: "task_registry".to_string(),
            alias_names: vec!["task_list".to_string()],
            description: "List background task records.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let tasks: Vec<TaskRecord> =
            load_json_or_default(&ctx.session_dir.join("tasks.json")).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&tasks)?,
            data: json!({"count": tasks.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for TaskUpdateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TaskUpdate".to_string(),
            capability_id: "task_registry".to_string(),
            alias_names: vec!["task_update".to_string()],
            description: "Update task status, notes, or output.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "task_id":{"type":"string"},
                    "status":{"type":"string"},
                    "notes":{"type":"string"},
                    "output":{"type":"string"}
                },
                "required":["task_id"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let id = input["task_id"]
            .as_str()
            .or_else(|| input["id"].as_str())
            .context("TaskUpdate.task_id is required")?;
        let mut tasks: Vec<TaskRecord> =
            load_json_or_default(&ctx.session_dir.join("tasks.json")).await?;
        let task = tasks
            .iter_mut()
            .find(|task| task.id == id)
            .with_context(|| format!("task `{id}` not found"))?;
        if let Some(status) = input["status"].as_str() {
            task.status = status.to_string();
        }
        if let Some(notes) = input["notes"].as_str() {
            task.notes = Some(notes.to_string());
        }
        if let Some(output) = input["output"].as_str() {
            task.output = Some(output.to_string());
        }
        task.updated_at = Utc::now();
        let snapshot = task.clone();
        save_json(&ctx.session_dir.join("tasks.json"), &tasks).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&snapshot)?,
            data: json!({"status": snapshot.status}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for TaskStopTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TaskStop".to_string(),
            capability_id: "task_registry".to_string(),
            alias_names: vec!["task_stop".to_string()],
            description: "Mark a task as stopped.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"task_id":{"type":"string"}},
                "required":["task_id"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        TaskUpdateTool
            .execute(
                ctx,
                json!({"task_id": input["task_id"].clone(), "status": "stopped"}),
            )
            .await
    }
}

#[async_trait]
impl ToolExecutor for TaskOutputTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TaskOutput".to_string(),
            capability_id: "task_registry".to_string(),
            alias_names: vec!["task_output".to_string()],
            description: "Read the captured output for a task.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"task_id":{"type":"string"}},
                "required":["task_id"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let task = find_task(
            &ctx.session_dir.join("tasks.json"),
            input["task_id"].as_str(),
        )
        .await?;
        let has_output = task.output.is_some();
        Ok(ToolOutput {
            success: has_output,
            content: task
                .output
                .unwrap_or_else(|| "no task output captured yet".to_string()),
            data: json!({"task_id": task.id, "stub": !has_output}),
            truncated: false,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TeamRecord {
    id: String,
    name: String,
    created_at: DateTime<Utc>,
}

#[async_trait]
impl ToolExecutor for TeamCreateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TeamCreate".to_string(),
            capability_id: "team_registry".to_string(),
            alias_names: vec!["team_create".to_string()],
            description: "Create a local team record.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"name":{"type":"string"}},
                "required":["name"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let name = input["name"]
            .as_str()
            .context("TeamCreate.name is required")?;
        let mut teams: Vec<TeamRecord> =
            load_json_or_default(&ctx.session_dir.join("teams.json")).await?;
        let team = TeamRecord {
            id: Uuid::new_v4().to_string(),
            name: name.to_string(),
            created_at: Utc::now(),
        };
        teams.push(team.clone());
        save_json(&ctx.session_dir.join("teams.json"), &teams).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&team)?,
            data: json!({"team_id": team.id}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for TeamDeleteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TeamDelete".to_string(),
            capability_id: "team_registry".to_string(),
            alias_names: vec!["team_delete".to_string()],
            description: "Delete a local team record.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"team_id":{"type":"string"},"id":{"type":"string"}},
                "required":["team_id"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let id = input["team_id"]
            .as_str()
            .or_else(|| input["id"].as_str())
            .context("TeamDelete.team_id is required")?;
        let mut teams: Vec<TeamRecord> =
            load_json_or_default(&ctx.session_dir.join("teams.json")).await?;
        let previous_len = teams.len();
        teams.retain(|team| team.id != id);
        if previous_len == teams.len() {
            bail!("team `{id}` not found");
        }
        save_json(&ctx.session_dir.join("teams.json"), &teams).await?;
        Ok(ToolOutput {
            success: true,
            content: format!("deleted team {}", id),
            data: json!({"team_id": id}),
            truncated: false,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CronRecord {
    id: String,
    schedule: String,
    prompt: String,
    created_at: DateTime<Utc>,
}

#[async_trait]
impl ToolExecutor for CronCreateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "CronCreate".to_string(),
            capability_id: "cron_registry".to_string(),
            alias_names: vec!["cron_create".to_string(), "ScheduleCron".to_string()],
            description: "Create a local cron record.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"schedule":{"type":"string"},"prompt":{"type":"string"}},
                "required":["schedule","prompt"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let schedule = input["schedule"]
            .as_str()
            .context("CronCreate.schedule is required")?;
        let prompt = input["prompt"]
            .as_str()
            .context("CronCreate.prompt is required")?;
        let mut records: Vec<CronRecord> =
            load_json_or_default(&ctx.session_dir.join("crons.json")).await?;
        let record = CronRecord {
            id: Uuid::new_v4().to_string(),
            schedule: schedule.to_string(),
            prompt: prompt.to_string(),
            created_at: Utc::now(),
        };
        records.push(record.clone());
        save_json(&ctx.session_dir.join("crons.json"), &records).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&record)?,
            data: json!({"cron_id": record.id}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for CronDeleteTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "CronDelete".to_string(),
            capability_id: "cron_registry".to_string(),
            alias_names: vec!["cron_delete".to_string()],
            description: "Delete a local cron record.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"cron_id":{"type":"string"}},
                "required":["cron_id"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let cron_id = input["cron_id"]
            .as_str()
            .context("CronDelete.cron_id is required")?;
        let mut records: Vec<CronRecord> =
            load_json_or_default(&ctx.session_dir.join("crons.json")).await?;
        let before = records.len();
        records.retain(|record| record.id != cron_id);
        if before == records.len() {
            bail!("cron `{cron_id}` not found");
        }
        save_json(&ctx.session_dir.join("crons.json"), &records).await?;
        Ok(ToolOutput {
            success: true,
            content: format!("deleted cron {}", cron_id),
            data: json!({"cron_id": cron_id}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for CronListTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "CronList".to_string(),
            capability_id: "cron_registry".to_string(),
            alias_names: vec!["cron_list".to_string()],
            description: "List local cron records.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let records: Vec<CronRecord> =
            load_json_or_default(&ctx.session_dir.join("crons.json")).await?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&records)?,
            data: json!({"count": records.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for LspTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "LSP".to_string(),
            capability_id: "workspace_symbols".to_string(),
            alias_names: vec!["lsp".to_string()],
            description: "Search workspace symbols using a lightweight local indexer.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"query":{"type":"string"}},
                "required":["query"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let query = input["query"].as_str().context("LSP.query is required")?;
        let indexer = WorkspaceIndexer::new(ctx.workspace_root.clone());
        let symbols = indexer.search(query)?;
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&symbols)?,
            data: json!({"count": symbols.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for ListMcpResourcesTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "ListMcpResources".to_string(),
            capability_id: "mcp_resources".to_string(),
            alias_names: vec!["list_mcp_resources".to_string()],
            description: "List files under .claw/mcp_resources.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, _input: Value) -> Result<ToolOutput> {
        let root = ctx.workspace_root.join(".claw/mcp_resources");
        let mut resources = Vec::new();
        if root.exists() {
            for entry in WalkDir::new(&root)
                .into_iter()
                .flatten()
                .filter(|entry| entry.file_type().is_file())
            {
                resources.push(entry.path().display().to_string());
            }
        }
        Ok(ToolOutput {
            success: true,
            content: serde_json::to_string_pretty(&resources)?,
            data: json!({"count": resources.len()}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for ReadMcpResourceTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "ReadMcpResource".to_string(),
            capability_id: "mcp_resources".to_string(),
            alias_names: vec!["read_mcp_resource".to_string()],
            description: "Read a resource file under .claw/mcp_resources.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"path":{"type":"string"}},
                "required":["path"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let resource_root = ctx.workspace_root.join(".claw/mcp_resources");
        let path = resolve_existing_workspace_path(
            &resource_root,
            input["path"]
                .as_str()
                .context("ReadMcpResource.path is required")?,
        )?;
        Ok(ToolOutput {
            success: true,
            content: tokio::fs::read_to_string(&path).await?,
            data: json!({"path": path}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for McpAuthTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "McpAuth".to_string(),
            capability_id: "mcp_auth".to_string(),
            alias_names: vec!["mcp_auth".to_string()],
            description: "Persist MCP auth metadata for later use.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"server":{"type":"string"},"token":{"type":"string"}},
                "required":["server","token"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        append_jsonl(&ctx.session_dir.join("mcp_auth.jsonl"), &input).await?;
        Ok(ToolOutput {
            success: true,
            content: "stored MCP auth metadata".to_string(),
            data: json!({"server": input["server"], "stored": true}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for McpTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "MCP".to_string(),
            capability_id: "mcp_proxy".to_string(),
            alias_names: vec!["mcp".to_string()],
            description: "Proxy simple MCP resource actions.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{
                    "action":{"type":"string"},
                    "path":{"type":"string"}
                },
                "required":["action"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        match input["action"].as_str().unwrap_or_default() {
            "list_resources" => ListMcpResourcesTool.execute(ctx, json!({})).await,
            "read_resource" => {
                ReadMcpResourceTool
                    .execute(ctx, json!({"path": input["path"].clone()}))
                    .await
            }
            _ => Ok(ToolOutput {
                success: false,
                content: "supported actions: list_resources, read_resource".to_string(),
                data: json!({"supported_actions": ["list_resources", "read_resource"]}),
                truncated: false,
            }),
        }
    }
}

#[async_trait]
impl ToolExecutor for RemoteTriggerTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "RemoteTrigger".to_string(),
            capability_id: "remote_trigger".to_string(),
            alias_names: vec!["remote_trigger".to_string()],
            description: "Append a remote trigger request into the session queue.".to_string(),
            permission: ToolPermission::Write,
            required_mode: PermissionMode::WorkspaceWrite,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({
                "type":"object",
                "properties":{"prompt":{"type":"string"}},
                "required":["prompt"]
            }),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let prompt = input["prompt"]
            .as_str()
            .context("RemoteTrigger.prompt is required")?;
        let path = ctx.session_dir.join("remote_triggers.jsonl");
        append_jsonl(
            &path,
            &json!({
                "id": Uuid::new_v4().to_string(),
                "created_at": Utc::now(),
                "prompt": prompt
            }),
        )
        .await?;
        Ok(ToolOutput {
            success: true,
            content: prompt.to_string(),
            data: json!({"path": path}),
            truncated: false,
        })
    }
}

#[async_trait]
impl ToolExecutor for TestingPermissionTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "TestingPermission".to_string(),
            capability_id: "testing_permission".to_string(),
            alias_names: vec!["testing_permission".to_string()],
            description: "Return the current permission mode for tests.".to_string(),
            permission: ToolPermission::Read,
            required_mode: PermissionMode::ReadOnly,
            implementation_status: ImplementationStatus::Real,
            input_schema: json!({"type":"object","properties":{"requires":{"type":"string"}}}),
        }
    }

    async fn execute(&self, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
        let required = input["requires"]
            .as_str()
            .map(parse_permission_mode)
            .transpose()?;
        let allowed = required.is_none_or(|required| ctx.permission_mode >= required);
        Ok(ToolOutput {
            success: allowed,
            content: ctx.permission_mode.as_str().to_string(),
            data: json!({"permission_mode": ctx.permission_mode.as_str(), "allowed": allowed}),
            truncated: false,
        })
    }
}

fn enforce_permission(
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

#[derive(Debug, Clone)]
struct ShellAssessment {
    required_mode: PermissionMode,
    semantics: &'static str,
    destructive: bool,
    warnings: Vec<String>,
}

fn assess_shell_command(command: &str, workspace_root: &Path) -> Result<ShellAssessment> {
    validate_shell_paths(command, workspace_root)?;
    let destructive = looks_destructive(command);
    let writes = looks_mutating_command(command);
    let mut warnings = Vec::new();
    if destructive {
        warnings.push("destructive command detected".to_string());
    }
    if command.contains("sed -i") || command.contains("sed -I") {
        warnings.push("sed in-place edit detected".to_string());
    }
    if contains_redirection(command) {
        warnings.push("shell redirection detected".to_string());
    }
    let (required_mode, semantics) = if destructive {
        (PermissionMode::DangerFullAccess, "destructive")
    } else if writes {
        (PermissionMode::WorkspaceWrite, "write")
    } else {
        (PermissionMode::ReadOnly, "read")
    };
    Ok(ShellAssessment {
        required_mode,
        semantics,
        destructive,
        warnings,
    })
}

fn looks_destructive(command: &str) -> bool {
    let lowered = command.to_ascii_lowercase();
    [
        "rm -rf", "mkfs", "dd if=", "shutdown", "reboot", "chmod -r", "chown -r",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
}

fn looks_mutating_command(command: &str) -> bool {
    let lowered = command.to_ascii_lowercase();
    contains_redirection(&lowered)
        || [
            "touch ",
            "mkdir ",
            "mv ",
            "cp ",
            "rm ",
            "sed -i",
            "perl -pi",
            "tee ",
            "chmod ",
            "chown ",
            "git commit",
            "git add",
            "git apply",
            "cargo fmt",
            "cargo fix",
        ]
        .iter()
        .any(|needle| lowered.contains(needle))
}

fn contains_redirection(command: &str) -> bool {
    [">", "1>", "2>", ">>", "1>>", "2>>"]
        .iter()
        .any(|needle| command.contains(needle))
}

fn validate_shell_paths(command: &str, workspace_root: &Path) -> Result<()> {
    let tokens = shell_words::split(command)
        .with_context(|| format!("unable to parse shell command safely: {command}"))?;
    let mut expect_target_path = false;
    let mut command_name = String::new();
    for token in tokens {
        if token.is_empty() {
            continue;
        }
        if command_name.is_empty() && !is_shell_control_token(&token) {
            command_name = token.clone();
            continue;
        }
        if matches!(token.as_str(), "|" | "&&" | "||" | ";") {
            command_name.clear();
            expect_target_path = false;
            continue;
        }
        if is_redirection_token(&token) {
            expect_target_path = true;
            continue;
        }
        if token.starts_with('-') {
            continue;
        }
        if token.contains("://") || token.contains('=') {
            expect_target_path = false;
            continue;
        }
        let mutating = looks_mutating_command(command_name.as_str());
        let should_validate = expect_target_path
            || is_path_like(&token)
            || command_expects_path(command_name.as_str());
        if should_validate {
            validate_shell_path_token(workspace_root, &token, mutating || expect_target_path)?;
        }
        expect_target_path = false;
    }
    Ok(())
}

fn validate_shell_path_token(root: &Path, token: &str, allow_create: bool) -> Result<()> {
    if token == "~" || token.starts_with("~/") {
        bail!("shell command path escapes workspace root");
    }
    if token.starts_with('/')
        || token.starts_with("./")
        || token.starts_with("../")
        || token.contains('/')
    {
        if allow_create && !Path::new(token).exists() {
            resolve_target_workspace_path(root, token)?;
        } else if Path::new(token).exists() {
            resolve_existing_workspace_path(root, token)?;
        } else if allow_create {
            resolve_target_workspace_path(root, token)?;
        }
    }
    Ok(())
}

fn is_path_like(token: &str) -> bool {
    token.starts_with('/')
        || token.starts_with("./")
        || token.starts_with("../")
        || token.starts_with("~/")
        || token.contains('/')
}

fn command_expects_path(command_name: &str) -> bool {
    matches!(
        command_name,
        "cat"
            | "ls"
            | "head"
            | "tail"
            | "grep"
            | "rg"
            | "sed"
            | "find"
            | "touch"
            | "mkdir"
            | "rm"
            | "mv"
            | "cp"
            | "chmod"
            | "chown"
            | "tee"
    )
}

fn is_redirection_token(token: &str) -> bool {
    matches!(token, ">" | ">>" | "1>" | "1>>" | "2>" | "2>>")
}

fn is_shell_control_token(token: &str) -> bool {
    matches!(token, "|" | "&&" | "||" | ";" | "(" | ")")
}

fn skill_roots(workspace_root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![workspace_root.join(".claw/skills")];
    if let Ok(home) = std::env::var("HOME") {
        roots.push(PathBuf::from(home).join(".codex/skills"));
    }
    roots
}

fn truncated_output(content: &str, limit: usize, data: Value) -> ToolOutput {
    if content.chars().count() <= limit {
        return ToolOutput {
            success: true,
            content: content.to_string(),
            data,
            truncated: false,
        };
    }
    ToolOutput {
        success: true,
        content: truncate_string(content, limit),
        data: merge_data(data, json!({"truncated": true})),
        truncated: true,
    }
}

fn merge_data(left: Value, right: Value) -> Value {
    let mut merged = match left {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    if let Value::Object(extra) = right {
        merged.extend(extra);
    }
    Value::Object(merged)
}

fn html_to_text(body: &str) -> String {
    let document = Html::parse_document(body);
    let selector = Selector::parse("body").expect("valid selector");
    let extracted = document
        .select(&selector)
        .flat_map(|node| node.text())
        .collect::<Vec<_>>()
        .join(" ");
    if extracted.trim().is_empty() {
        body.to_string()
    } else {
        extracted
    }
}

fn truncate_string(text: &str, limit: usize) -> String {
    let mut output = text.chars().take(limit).collect::<String>();
    output.push_str("\n…[truncated]");
    output
}

fn which_shell(candidates: &[&str]) -> Option<String> {
    for candidate in candidates {
        if std::process::Command::new("sh")
            .arg("-lc")
            .arg(format!("command -v {}", candidate))
            .output()
            .ok()
            .filter(|output| output.status.success())
            .is_some()
        {
            return Some((*candidate).to_string());
        }
    }
    None
}

fn repl_command(language: &str, code: &str) -> Result<(String, Vec<String>)> {
    let lowered = language.to_ascii_lowercase();
    match lowered.as_str() {
        "python" | "python3" => Ok((
            "python3".to_string(),
            vec!["-c".to_string(), code.to_string()],
        )),
        "javascript" | "js" | "node" => {
            Ok(("node".to_string(), vec!["-e".to_string(), code.to_string()]))
        }
        "bash" | "sh" | "shell" => Ok((
            "bash".to_string(),
            vec!["-lc".to_string(), code.to_string()],
        )),
        other => Err(anyhow!("unsupported REPL language `{other}`")),
    }
}

fn parse_permission_mode(value: &str) -> Result<PermissionMode> {
    match value {
        "read_only" | "read-only" => Ok(PermissionMode::ReadOnly),
        "workspace_write" | "workspace-write" => Ok(PermissionMode::WorkspaceWrite),
        "danger_full_access" | "danger-full-access" => Ok(PermissionMode::DangerFullAccess),
        other => Err(anyhow!("unsupported permission mode `{other}`")),
    }
}

fn canonical_workspace_root(root: &Path) -> Result<PathBuf> {
    match root.canonicalize() {
        Ok(path) => Ok(path),
        Err(_) => Ok(root.to_path_buf()),
    }
}

fn resolve_existing_workspace_path(root: &Path, raw: &str) -> Result<PathBuf> {
    let joined = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
    };
    let canonical = joined
        .canonicalize()
        .with_context(|| format!("path not found: {}", joined.display()))?;
    ensure_within_root(root, &canonical)?;
    Ok(canonical)
}

fn resolve_target_workspace_path(root: &Path, raw: &str) -> Result<PathBuf> {
    let joined = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
    };
    let mut ancestor = joined.as_path();
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .with_context(|| format!("path escapes workspace: {}", joined.display()))?;
    }
    let canonical_ancestor = ancestor.canonicalize()?;
    ensure_within_root(root, &canonical_ancestor)?;
    let suffix = joined
        .strip_prefix(ancestor)
        .with_context(|| format!("path escapes workspace: {}", joined.display()))?;
    Ok(canonical_ancestor.join(suffix))
}

fn ensure_within_root(root: &Path, candidate: &Path) -> Result<()> {
    let root = canonical_workspace_root(root)?;
    if !candidate.starts_with(&root) {
        bail!("path escapes workspace root");
    }
    Ok(())
}

async fn load_json_or_default<T>(path: &Path) -> Result<T>
where
    T: DeserializeOwned + Default,
{
    match tokio::fs::read_to_string(path).await {
        Ok(content) => Ok(serde_json::from_str(&content)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error.into()),
    }
}

async fn save_json<T>(path: &Path, value: &T) -> Result<()>
where
    T: Serialize,
{
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, serde_json::to_string_pretty(value)?).await?;
    Ok(())
}

async fn append_jsonl(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    file.write_all(serde_json::to_string(value)?.as_bytes())
        .await?;
    file.write_all(b"\n").await?;
    Ok(())
}

async fn find_task(path: &Path, id: Option<&str>) -> Result<TaskRecord> {
    let id = id.context("task id is required")?;
    let tasks: Vec<TaskRecord> = load_json_or_default(path).await?;
    tasks
        .into_iter()
        .find(|task| task.id == id)
        .with_context(|| format!("task `{id}` not found"))
}

async fn load_toml_table(path: &Path) -> Result<Map<String, Value>> {
    match tokio::fs::read_to_string(path).await {
        Ok(content) => {
            let value: toml::Value = toml::from_str(&content)?;
            Ok(toml_value_to_json(value)
                .as_object()
                .cloned()
                .unwrap_or_default())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error.into()),
    }
}

async fn save_toml_table(path: &Path, table: &Map<String, Value>) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let value = json_value_to_toml(Value::Object(table.clone()))?;
    tokio::fs::write(path, toml::to_string_pretty(&value)?).await?;
    Ok(())
}

fn toml_value_to_json(value: toml::Value) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn json_value_to_toml(value: Value) -> Result<toml::Value> {
    match value {
        Value::Null => Ok(toml::Value::String(String::new())),
        Value::Bool(value) => Ok(toml::Value::Boolean(value)),
        Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                Ok(toml::Value::Integer(integer))
            } else if let Some(float) = value.as_f64() {
                Ok(toml::Value::Float(float))
            } else {
                Err(anyhow!("unsupported numeric value in toml conversion"))
            }
        }
        Value::String(value) => Ok(toml::Value::String(value)),
        Value::Array(values) => Ok(toml::Value::Array(
            values
                .into_iter()
                .map(json_value_to_toml)
                .collect::<Result<Vec<_>>>()?,
        )),
        Value::Object(values) => {
            let mut table = toml::map::Map::new();
            for (key, value) in values {
                table.insert(key, json_value_to_toml(value)?);
            }
            Ok(toml::Value::Table(table))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_context(root: &Path) -> ToolContext {
        ToolContext {
            cwd: root.to_path_buf(),
            workspace_root: root.to_path_buf(),
            session_dir: root.join(".session"),
            config_path: root.join(".claw/config.toml"),
            permission_mode: PermissionMode::DangerFullAccess,
            max_output_chars: 4000,
            registered_tools: built_in_specs(),
        }
    }

    #[tokio::test]
    async fn write_is_blocked_in_read_only_mode() {
        let temp = tempfile::tempdir().unwrap();
        let mut ctx = test_context(temp.path());
        ctx.permission_mode = PermissionMode::ReadOnly;
        let registry = ToolRegistry::built_in();
        let error = registry
            .execute(
                "write_file",
                ctx,
                json!({"path":"demo.txt","content":"hello"}),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("requires workspace-write"));
    }

    #[tokio::test]
    async fn tool_search_finds_aliases() {
        let temp = tempfile::tempdir().unwrap();
        let output = ToolSearchTool
            .execute(
                test_context(temp.path()),
                json!({"query":"read_file","max_results":5}),
            )
            .await
            .unwrap();
        assert!(output.content.contains("read_file"));
    }

    #[tokio::test]
    async fn notebook_edit_replaces_cell_source() {
        let temp = tempfile::tempdir().unwrap();
        let notebook = json!({
            "cells": [{
                "cell_type":"code",
                "id":"cell-1",
                "metadata":{},
                "source":["print('hi')\n"]
            }]
        });
        tokio::fs::write(
            temp.path().join("demo.ipynb"),
            serde_json::to_string_pretty(&notebook).unwrap(),
        )
        .await
        .unwrap();
        NotebookEditTool
            .execute(
                test_context(temp.path()),
                json!({
                    "notebook_path":"demo.ipynb",
                    "cell_id":"cell-1",
                    "new_source":"print('bye')",
                    "edit_mode":"replace"
                }),
            )
            .await
            .unwrap();
        let saved = tokio::fs::read_to_string(temp.path().join("demo.ipynb"))
            .await
            .unwrap();
        assert!(saved.contains("print('bye')"));
    }

    #[tokio::test]
    async fn todo_write_persists_items() {
        let temp = tempfile::tempdir().unwrap();
        TodoWriteTool
            .execute(
                test_context(temp.path()),
                json!({"todos":[{"content":"one","activeForm":"doing one","status":"in_progress"}]}),
            )
            .await
            .unwrap();
        let saved = tokio::fs::read_to_string(temp.path().join(".session/todos.json"))
            .await
            .unwrap();
        assert!(saved.contains("doing one"));
    }

    #[tokio::test]
    async fn bash_enforces_semantic_permission_levels() {
        let temp = tempfile::tempdir().unwrap();
        tokio::fs::write(temp.path().join("demo.txt"), "hello\n")
            .await
            .unwrap();
        let registry = ToolRegistry::built_in();

        let mut read_only = test_context(temp.path());
        read_only.permission_mode = PermissionMode::ReadOnly;
        let read = registry
            .execute(
                "bash",
                read_only.clone(),
                json!({"command":"cat ./demo.txt"}),
            )
            .await
            .unwrap();
        assert!(read.success);
        assert_eq!(read.data["required_mode"], "read-only");

        let write_error = registry
            .execute("bash", read_only, json!({"command":"touch ./created.txt"}))
            .await
            .unwrap_err();
        assert!(write_error.to_string().contains("requires workspace-write"));

        let mut workspace_write = test_context(temp.path());
        workspace_write.permission_mode = PermissionMode::WorkspaceWrite;
        let destructive_error = registry
            .execute(
                "bash",
                workspace_write,
                json!({"command":"rm -rf ./demo.txt"}),
            )
            .await
            .unwrap_err();
        assert!(
            destructive_error
                .to_string()
                .contains("requires danger-full-access")
        );
    }

    #[tokio::test]
    async fn bash_blocks_paths_outside_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        tokio::fs::write(outside.path().join("secret.txt"), "nope")
            .await
            .unwrap();
        let ctx = test_context(temp.path());
        let registry = ToolRegistry::built_in();
        let error = registry
            .execute(
                "bash",
                ctx,
                json!({"command": format!("cat {}", outside.path().join("secret.txt").display())}),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("path escapes workspace root"));
    }

    #[tokio::test]
    async fn read_file_rejects_binary_and_large_files() {
        let temp = tempfile::tempdir().unwrap();
        tokio::fs::write(temp.path().join("demo.bin"), [0, 159, 146, 150])
            .await
            .unwrap();
        let binary_error = ReadFileTool
            .execute(test_context(temp.path()), json!({"path":"demo.bin"}))
            .await
            .unwrap_err();
        assert!(
            binary_error
                .to_string()
                .contains("binary file reads are not supported")
        );

        let large = "a".repeat((MAX_TEXT_FILE_BYTES as usize) + 1);
        tokio::fs::write(temp.path().join("large.txt"), large)
            .await
            .unwrap();
        let large_error = ReadFileTool
            .execute(test_context(temp.path()), json!({"path":"large.txt"}))
            .await
            .unwrap_err();
        assert!(large_error.to_string().contains("max readable size"));
    }

    #[tokio::test]
    async fn write_file_rejects_large_content_and_registry_truncates() {
        let temp = tempfile::tempdir().unwrap();
        let write_error = WriteFileTool
            .execute(
                test_context(temp.path()),
                json!({"path":"demo.txt","content":"x".repeat(MAX_WRITE_BYTES + 1)}),
            )
            .await
            .unwrap_err();
        assert!(write_error.to_string().contains("max writable size"));

        let mut ctx = test_context(temp.path());
        ctx.max_output_chars = 12;
        let output = ToolRegistry::built_in()
            .execute(
                "StructuredOutput",
                ctx,
                json!({"content":"1234567890abcdefghijklmnopqrstuvwxyz"}),
            )
            .await
            .unwrap();
        assert!(output.truncated);
        assert!(output.content.contains("[truncated]"));
        assert_eq!(output.data["truncated"], true);
    }

    #[tokio::test]
    async fn promoted_tools_persist_state() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = test_context(temp.path());

        let cron = CronCreateTool
            .execute(
                ctx.clone(),
                json!({"schedule":"0 9 * * 1","prompt":"weekly sync"}),
            )
            .await
            .unwrap();
        assert!(cron.success);

        let team = TeamCreateTool
            .execute(ctx.clone(), json!({"name":"core"}))
            .await
            .unwrap();
        assert!(team.success);

        let auth = McpAuthTool
            .execute(ctx.clone(), json!({"server":"local-test","token":"secret"}))
            .await
            .unwrap();
        assert_eq!(auth.data["stored"], true);

        tokio::fs::create_dir_all(temp.path().join(".claw/mcp_resources"))
            .await
            .unwrap();
        tokio::fs::write(temp.path().join(".claw/mcp_resources/demo.txt"), "resource")
            .await
            .unwrap();
        let list = McpTool
            .execute(ctx, json!({"action":"list_resources"}))
            .await
            .unwrap();
        assert!(list.content.contains("demo.txt"));
    }
}
