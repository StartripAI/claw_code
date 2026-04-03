use anyhow::{Context, Result, anyhow};
use api_client::{
    AssistantTurn, Message, ModelProvider, ProviderConfig, ProviderRequest, Role, ToolDefinition,
    Usage, ensure_model_supported, provider_config_from_env, provider_from_config,
};
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use plugins::{PluginEvent, PluginManager};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tools::{PermissionMode, ToolContext, ToolDispatch, ToolOutput, ToolRegistry, ToolSpec};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_provider_config")]
    pub provider: ProviderConfig,
    #[serde(default = "default_permission_mode")]
    pub permission_mode: PermissionMode,
    pub data_dir: PathBuf,
    pub cwd: PathBuf,
    #[serde(default = "default_max_output_chars")]
    pub max_output_chars: usize,
    #[serde(default = "default_max_turns")]
    pub max_turns: usize,
    #[serde(default = "default_max_token_budget")]
    pub max_token_budget: u64,
    #[serde(default = "default_auto_compact_threshold")]
    pub auto_compact_threshold: usize,
}

impl AppConfig {
    pub fn config_path(cwd: &Path) -> PathBuf {
        if let Some(project_dirs) = ProjectDirs::from("ai", "startrip", "clawcode") {
            project_dirs.config_dir().join("config.toml")
        } else {
            cwd.join(".claw/config.toml")
        }
    }

    pub fn default_for(cwd: &Path) -> Self {
        let data_dir = if let Some(project_dirs) = ProjectDirs::from("ai", "startrip", "clawcode") {
            project_dirs.data_dir().to_path_buf()
        } else {
            cwd.join(".claw/state")
        };
        Self {
            provider: provider_config_from_env(),
            permission_mode: PermissionMode::DangerFullAccess,
            data_dir,
            cwd: cwd.to_path_buf(),
            max_output_chars: 12_000,
            max_turns: 25,
            max_token_budget: 0, // 0 = unlimited
            auto_compact_threshold: 100,
        }
    }

    async fn load_or_create(cwd: &Path) -> Result<Self> {
        let config_path = Self::config_path(cwd);
        let mut config = if config_path.exists() {
            let body = tokio::fs::read_to_string(&config_path).await?;
            toml::from_str::<AppConfig>(&body)?
        } else {
            let config = AppConfig::default_for(cwd);
            if let Some(parent) = config_path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&config_path, toml::to_string_pretty(&config)?).await?;
            config
        };
        config.cwd = cwd.to_path_buf();
        ensure_model_supported(&config.provider)?;
        Ok(config)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub cwd: PathBuf,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub memory: Vec<String>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub plan_mode: bool,
    #[serde(default)]
    pub worktree_mode: bool,
    #[serde(default)]
    pub compacted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub updated_at: DateTime<Utc>,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamingEvent {
    Status {
        phase: String,
    },
    ToolRequest {
        name: String,
        arguments: Value,
    },
    ToolResult {
        name: String,
        success: bool,
    },
    MessageDelta {
        content: String,
    },
    UsageDelta {
        input_tokens: u64,
        output_tokens: u64,
    },
    FinalMessage {
        content: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptExecution {
    pub turn: AssistantTurn,
    pub events: Vec<StreamingEvent>,
}

#[derive(Clone)]
pub struct SessionStore {
    base_dir: PathBuf,
}

impl SessionStore {
    pub fn new(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    pub async fn save(&self, session: &SessionState) -> Result<()> {
        tokio::fs::create_dir_all(self.base_dir.join(&session.id)).await?;
        let path = self.base_dir.join(&session.id).join("session.json");
        tokio::fs::write(path, serde_json::to_string_pretty(session)?).await?;
        Ok(())
    }

    pub async fn load(&self, id: &str) -> Result<SessionState> {
        let path = self.base_dir.join(id).join("session.json");
        Ok(serde_json::from_str(
            &tokio::fs::read_to_string(path).await?,
        )?)
    }

    pub async fn list(&self) -> Result<Vec<SessionSummary>> {
        let mut sessions = Vec::new();
        tokio::fs::create_dir_all(&self.base_dir).await?;
        let mut entries = tokio::fs::read_dir(&self.base_dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path().join("session.json");
            if !path.exists() {
                continue;
            }
            let session: SessionState =
                serde_json::from_str(&tokio::fs::read_to_string(path).await?)?;
            sessions.push(SessionSummary {
                id: session.id,
                updated_at: session.updated_at,
                preview: session
                    .messages
                    .last()
                    .map(|message| message.content.chars().take(80).collect())
                    .unwrap_or_default(),
            });
        }
        sessions.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        Ok(sessions)
    }

    pub fn session_dir(&self, id: &str) -> PathBuf {
        self.base_dir.join(id)
    }
}

pub struct AppRuntime {
    pub config: AppConfig,
    provider: Arc<dyn ModelProvider>,
    tools: Arc<dyn ToolDispatch>,
    plugins: PluginManager,
    store: SessionStore,
    pub session: SessionState,
}

impl AppRuntime {
    pub async fn bootstrap(cwd: PathBuf) -> Result<Self> {
        Self::bootstrap_with_dispatch(cwd, Arc::new(ToolRegistry::built_in())).await
    }

    pub async fn bootstrap_with_dispatch(
        cwd: PathBuf,
        dispatch: Arc<dyn ToolDispatch>,
    ) -> Result<Self> {
        let config = AppConfig::load_or_create(&cwd).await?;
        let store = SessionStore::new(config.data_dir.join("sessions"));
        let session = fresh_session(cwd);
        Ok(Self {
            provider: Arc::from(provider_from_config(config.provider.clone())),
            tools: dispatch,
            plugins: PluginManager::built_in(config.data_dir.join("plugin-events")),
            store,
            config,
            session,
        })
    }

    pub async fn persist_config(&self) -> Result<()> {
        let path = AppConfig::config_path(&self.config.cwd);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(path, toml::to_string_pretty(&self.config)?).await?;
        Ok(())
    }

    pub fn tool_specs(&self) -> Vec<ToolSpec> {
        self.tools.tool_specs()
    }

    pub async fn run_tool(&self, name: &str, input: Value) -> Result<ToolOutput> {
        self.tools.dispatch(name, self.tool_context(), input).await
    }

    pub async fn execute_prompt(&mut self, prompt: &str) -> Result<PromptExecution> {
        let mut events = vec![StreamingEvent::Status {
            phase: "prompt_received".to_string(),
        }];

        // Always update system prompt to reflect current model/permissions/memory
        let system_prompt = self.build_system_prompt();
        if !self.session.messages.is_empty() && self.session.messages[0].role == Role::System {
            // Update existing system prompt in-place
            self.session.messages[0].content = system_prompt;
        } else {
            // Insert new system prompt at the start
            self.session.messages.insert(
                0,
                Message {
                    role: Role::System,
                    content: system_prompt,
                    name: None,
                    tool_calls: vec![],
                },
            );
        }

        self.session.messages.push(Message {
            role: Role::User,
            content: prompt.to_string(),
            name: None,
            tool_calls: vec![],
        });
        self.emit("user_prompt", json!({ "prompt": prompt }))
            .await?;

        // Auto-compact if message count exceeds threshold
        if self.session.messages.len() > self.config.auto_compact_threshold {
            let _ = self.compact_session().await;
            events.push(StreamingEvent::Status {
                phase: "auto_compacted".to_string(),
            });
        }

        let max_turns = self.config.max_turns;
        for turn_idx in 0..max_turns {
            // Token budget enforcement
            if self.config.max_token_budget > 0 {
                let total = self.session.usage.input_tokens + self.session.usage.output_tokens;
                if total >= self.config.max_token_budget {
                    self.session.updated_at = Utc::now();
                    self.store.save(&self.session).await?;
                    return Err(anyhow!(
                        "token budget exhausted ({} / {} tokens used)",
                        total,
                        self.config.max_token_budget
                    ));
                }
            }

            events.push(StreamingEvent::Status {
                phase: format!("provider_request_turn_{}", turn_idx),
            });
            let turn = self
                .provider
                .generate(ProviderRequest {
                    model: self.config.provider.model.clone(),
                    messages: self.session.messages.clone(),
                    tools: self
                        .tools
                        .tool_specs()
                        .into_iter()
                        .map(|tool| ToolDefinition {
                            name: tool.name,
                            description: tool.description,
                            input_schema: tool.input_schema,
                        })
                        .collect(),
                    temperature: self.config.provider.temperature,
                    metadata: json!({
                        "session_id": self.session.id,
                        "cwd": self.config.cwd,
                        "permission_mode": self.config.permission_mode.as_str(),
                        "turn": turn_idx,
                    }),
                })
                .await?;

            self.session.usage.input_tokens += turn.usage.input_tokens;
            self.session.usage.output_tokens += turn.usage.output_tokens;
            events.push(StreamingEvent::UsageDelta {
                input_tokens: turn.usage.input_tokens,
                output_tokens: turn.usage.output_tokens,
            });

            if !turn.tool_uses.is_empty() || !turn.content.trim().is_empty() {
                self.session.messages.push(Message {
                    role: Role::Assistant,
                    content: turn.content.clone(),
                    name: None,
                    tool_calls: turn.tool_uses.clone(),
                });
                if !turn.content.trim().is_empty() {
                    events.push(StreamingEvent::MessageDelta {
                        content: turn.content.clone(),
                    });
                }
            }

            if turn.tool_uses.is_empty() {
                self.session.updated_at = Utc::now();
                self.store.save(&self.session).await?;
                events.push(StreamingEvent::FinalMessage {
                    content: turn.content.clone(),
                });
                self.emit(
                    "assistant_response",
                    json!({ "content": turn.content, "tool_uses": 0, "turns": turn_idx + 1 }),
                )
                .await?;
                return Ok(PromptExecution { turn, events });
            }

            for tool_use in &turn.tool_uses {
                events.push(StreamingEvent::ToolRequest {
                    name: tool_use.name.clone(),
                    arguments: tool_use.arguments.clone(),
                });
                let result = match self
                    .run_tool(&tool_use.name, tool_use.arguments.clone())
                    .await
                {
                    Ok(result) => result,
                    Err(err) => ToolOutput {
                        success: false,
                        content: format!("Error executing tool `{}`: {}", tool_use.name, err),
                        data: json!({"error": true}),
                        truncated: false,
                    },
                };
                // Use tool_use ID if present (for native Anthropic tool_result routing),
                // fall back to tool name
                let result_name = tool_use.id.clone().unwrap_or_else(|| tool_use.name.clone());
                self.session.messages.push(Message {
                    role: Role::Tool,
                    content: result.content.clone(),
                    name: Some(result_name),
                    tool_calls: vec![],
                });
                events.push(StreamingEvent::ToolResult {
                    name: tool_use.name.clone(),
                    success: result.success,
                });
                self.emit(
                    "tool_result",
                    json!({
                        "tool": tool_use.name,
                        "success": result.success,
                        "truncated": result.truncated,
                    }),
                )
                .await?;
            }
        }
        Err(anyhow!("tool loop reached max iterations ({})", max_turns))
    }

    pub async fn send_user_prompt(&mut self, prompt: &str) -> Result<AssistantTurn> {
        Ok(self.execute_prompt(prompt).await?.turn)
    }

    pub async fn doctor_report(&self) -> Result<Value> {
        Ok(json!({
            "provider": format!("{:?}", self.provider.kind()),
            "model": self.config.provider.model,
            "permission_mode": self.config.permission_mode.as_str(),
            "cwd": self.config.cwd,
            "config_path": AppConfig::config_path(&self.config.cwd),
            "session_id": self.session.id,
            "tool_count": self.tools.tool_specs().len(),
        }))
    }

    pub fn status_report(&self) -> Value {
        json!({
            "session_id": self.session.id,
            "model": self.config.provider.model,
            "permission_mode": self.config.permission_mode.as_str(),
            "plan_mode": self.session.plan_mode,
            "worktree_mode": self.session.worktree_mode,
            "message_count": self.session.messages.len(),
            "memory_entries": self.session.memory.len(),
            "usage": self.usage_report(),
        })
    }

    pub fn usage_report(&self) -> Value {
        json!({
            "input_tokens": self.session.usage.input_tokens,
            "output_tokens": self.session.usage.output_tokens,
            "total_tokens": self.session.usage.input_tokens + self.session.usage.output_tokens,
        })
    }

    pub async fn list_sessions(&self) -> Result<Vec<SessionSummary>> {
        self.store.list().await
    }

    pub async fn resume_session(&mut self, id: &str) -> Result<()> {
        self.session = self.store.load(id).await?;
        Ok(())
    }

    pub async fn save_session(&mut self) -> Result<()> {
        self.session.updated_at = Utc::now();
        self.store.save(&self.session).await
    }

    pub fn add_memory(&mut self, entry: String) {
        self.session.memory.push(entry);
        self.session.updated_at = Utc::now();
    }

    pub fn memories(&self) -> &[String] {
        &self.session.memory
    }

    pub async fn configure(&mut self, key: &str, value: &str) -> Result<()> {
        match key {
            "model" => self.config.provider.model = value.to_string(),
            "provider" => {
                self.config.provider.kind = match value {
                    "anthropic" => api_client::ProviderKind::Anthropic,
                    "openai-compatible" | "openai" => api_client::ProviderKind::OpenAiCompatible,
                    _ => api_client::ProviderKind::Mock,
                };
                self.provider = Arc::from(provider_from_config(self.config.provider.clone()));
            }
            "permission_mode" | "permissions" => {
                self.config.permission_mode = parse_permission_mode(value)?;
            }
            "max_output_chars" => {
                self.config.max_output_chars = value.parse::<usize>()?;
            }
            "max_turns" => {
                self.config.max_turns = value.parse::<usize>()?;
            }
            "max_token_budget" | "token_budget" => {
                self.config.max_token_budget = value.parse::<u64>()?;
            }
            "auto_compact_threshold" => {
                self.config.auto_compact_threshold = value.parse::<usize>()?;
            }
            _ => return Err(anyhow!("unknown config key `{key}`")),
        }
        self.persist_config().await?;
        Ok(())
    }

    pub fn permissions_report(&self) -> Value {
        json!({
            "permission_mode": self.config.permission_mode.as_str(),
            "allowed_modes": ["read-only", "workspace-write", "danger-full-access"],
        })
    }

    pub fn version_report(&self) -> Value {
        json!({
            "name": env!("CARGO_PKG_NAME"),
            "version": env!("CARGO_PKG_VERSION"),
        })
    }

    pub fn set_plan_mode(&mut self, enabled: bool) {
        self.session.plan_mode = enabled;
        self.session.updated_at = Utc::now();
    }

    pub fn set_worktree_mode(&mut self, enabled: bool) {
        self.session.worktree_mode = enabled;
        self.session.updated_at = Utc::now();
    }

    pub async fn clear_session(&mut self) -> Result<String> {
        self.save_session().await?;
        let previous = self.session.id.clone();
        self.session = fresh_session(self.config.cwd.clone());
        self.emit(
            "session_cleared",
            json!({"previous_session_id": previous, "new_session_id": self.session.id}),
        )
        .await?;
        Ok(previous)
    }

    pub async fn compact_session(&mut self) -> Result<Value> {
        if self.session.messages.len() <= 12 {
            return Ok(json!({"compacted": false, "kept_messages": self.session.messages.len()}));
        }
        let dropped = self.session.messages.len().saturating_sub(12);
        let summary = format!(
            "Compacted {} earlier messages on {}.",
            dropped,
            Utc::now().to_rfc3339()
        );
        self.session.memory.push(summary);
        // Always preserve the system prompt (messages[0]) if present
        let system_msg = if !self.session.messages.is_empty()
            && self.session.messages[0].role == Role::System
        {
            Some(self.session.messages[0].clone())
        } else {
            None
        };
        let non_system: Vec<_> = self
            .session
            .messages
            .iter()
            .filter(|m| m.role != Role::System)
            .collect();
        let keep_count = 11; // 11 non-system + 1 system = 12 total
        let tail: Vec<_> = non_system
            .iter()
            .rev()
            .take(keep_count)
            .cloned()
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut new_messages = Vec::new();
        if let Some(sys) = system_msg {
            new_messages.push(sys);
        }
        new_messages.extend(tail);
        self.session.messages = new_messages;
        self.session.compacted_at = Some(Utc::now());
        self.session.updated_at = Utc::now();
        self.save_session().await?;
        Ok(json!({
            "compacted": true,
            "remaining_messages": self.session.messages.len(),
            "memory_entries": self.session.memory.len()
        }))
    }

    pub async fn export_session(&self, path: Option<PathBuf>) -> Result<PathBuf> {
        let path = path.unwrap_or_else(|| {
            self.store
                .session_dir(&self.session.id)
                .join(format!("{}.json", self.session.id))
        });
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&path, serde_json::to_string_pretty(&self.session)?).await?;
        Ok(path)
    }

    pub async fn session_report(&self) -> Result<Value> {
        Ok(json!({
            "current": self.session.id,
            "sessions": self.list_sessions().await?,
        }))
    }

    pub async fn mcp_report(&self) -> Result<Value> {
        let output = self.run_tool("ListMcpResources", json!({})).await?;
        Ok(json!({
            "resources": serde_json::from_str::<Value>(&output.content).unwrap_or(Value::String(output.content)),
        }))
    }

    pub async fn review_diff(&self) -> Result<String> {
        let output = tokio::process::Command::new("git")
            .args([
                "-C",
                &self.config.cwd.display().to_string(),
                "diff",
                "--stat",
            ])
            .output()
            .await
            .context("failed to run git diff --stat")?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn build_system_prompt(&self) -> String {
        let tool_names: Vec<String> = self
            .tools
            .tool_specs()
            .iter()
            .map(|t| t.name.clone())
            .collect();
        let mut parts = Vec::new();

        parts.push(format!(
            "You are ClawCode, a powerful AI coding assistant running in {cwd}.",
            cwd = self.config.cwd.display()
        ));

        parts.push(format!(
            "Environment:\n- OS: {os}\n- Model: {model}\n- Permission mode: {perm}\n- Session: {session}\n- Working directory: {cwd}",
            os = std::env::consts::OS,
            model = self.config.provider.model,
            perm = self.config.permission_mode.as_str(),
            session = self.session.id,
            cwd = self.config.cwd.display(),
        ));

        if self.session.plan_mode {
            parts.push(
                "You are currently in PLAN MODE. Do not make changes to files. \
                 Instead, describe what changes should be made and why."
                    .to_string(),
            );
        }

        if !self.session.memory.is_empty() {
            let memory_block = self
                .session
                .memory
                .iter()
                .map(|m| format!("- {}", m))
                .collect::<Vec<_>>()
                .join("\n");
            parts.push(format!("Session memory:\n{}", memory_block));
        }

        parts.push(format!(
            "Available tools ({count}): {tools}",
            count = tool_names.len(),
            tools = tool_names.join(", ")
        ));

        parts.push(
            "Instructions:\n\
             - Use tools to accomplish the user's task\n\
             - Always read files before editing them\n\
             - Prefer edit_file over write_file for existing files\n\
             - Run tests and linters after making changes\n\
             - Explain your reasoning briefly before acting"
                .to_string(),
        );

        parts.join("\n\n")
    }

    fn tool_context(&self) -> ToolContext {
        ToolContext {
            cwd: self.config.cwd.clone(),
            workspace_root: self.config.cwd.clone(),
            session_dir: self.store.session_dir(&self.session.id),
            config_path: AppConfig::config_path(&self.config.cwd),
            permission_mode: self.config.permission_mode,
            max_output_chars: self.config.max_output_chars,
            registered_tools: self.tools.tool_specs(),
        }
    }

    async fn emit(&self, name: &str, payload: Value) -> Result<()> {
        self.plugins
            .emit(PluginEvent {
                name: name.to_string(),
                session_id: self.session.id.clone(),
                created_at: Utc::now(),
                payload,
            })
            .await
    }
}

fn parse_permission_mode(value: &str) -> Result<PermissionMode> {
    match value {
        "read_only" | "read-only" => Ok(PermissionMode::ReadOnly),
        "workspace_write" | "workspace-write" | "default" => Ok(PermissionMode::WorkspaceWrite),
        "danger_full_access" | "danger-full-access" => Ok(PermissionMode::DangerFullAccess),
        other => Err(anyhow!("unsupported permission mode `{other}`")),
    }
}

fn default_provider_config() -> ProviderConfig {
    provider_config_from_env()
}

fn default_permission_mode() -> PermissionMode {
    PermissionMode::DangerFullAccess
}

fn default_max_output_chars() -> usize {
    12_000
}

fn default_max_turns() -> usize {
    25
}

fn default_max_token_budget() -> u64 {
    0 // 0 = unlimited
}

fn default_auto_compact_threshold() -> usize {
    100
}

fn fresh_session(cwd: PathBuf) -> SessionState {
    SessionState {
        id: Uuid::new_v4().to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        cwd,
        messages: Vec::new(),
        memory: Vec::new(),
        usage: Usage::default(),
        plan_mode: false,
        worktree_mode: false,
        compacted_at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_runtime_executes_tool_loop() {
        let temp = tempfile::tempdir().unwrap();
        let mut runtime = AppRuntime::bootstrap(temp.path().to_path_buf())
            .await
            .unwrap();
        let execution = runtime
            .execute_prompt("tool:StructuredOutput {\"content\":\"hello from tool\"}")
            .await
            .unwrap();
        let last = runtime.session.messages.last().unwrap();
        assert_eq!(last.role, Role::Assistant);
        assert!(last.content.contains("Tool `StructuredOutput` completed"));
        assert!(!execution.events.is_empty());
    }

    #[tokio::test]
    async fn clear_session_rotates_id() {
        let temp = tempfile::tempdir().unwrap();
        let mut runtime = AppRuntime::bootstrap(temp.path().to_path_buf())
            .await
            .unwrap();
        let first = runtime.session.id.clone();
        runtime.clear_session().await.unwrap();
        assert_ne!(first, runtime.session.id);
    }

    #[tokio::test]
    async fn token_budget_enforcement() {
        let temp = tempfile::tempdir().unwrap();
        let mut runtime = AppRuntime::bootstrap(temp.path().to_path_buf())
            .await
            .unwrap();
        // Set a very small budget
        runtime.config.max_token_budget = 10;
        // Pre-seed usage above the budget
        runtime.session.usage.input_tokens = 8;
        runtime.session.usage.output_tokens = 5;

        let result = runtime.execute_prompt("hello").await;
        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("token budget exhausted"));
    }

    #[tokio::test]
    async fn default_config_has_expected_values() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = AppRuntime::bootstrap(temp.path().to_path_buf())
            .await
            .unwrap();
        assert_eq!(runtime.config.max_turns, 25);
        assert_eq!(runtime.config.max_token_budget, 0);
        assert_eq!(runtime.config.auto_compact_threshold, 100);
    }
}
