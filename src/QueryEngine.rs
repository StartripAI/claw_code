use anyhow::Result;
use runtime::{AppRuntime, PromptExecution, SessionSummary};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tools::{ToolContext, ToolOutput, ToolSpec};

pub struct QueryEngine {
    runtime: AppRuntime,
    tools: Arc<crate::tools::RootToolRegistry>,
}

impl QueryEngine {
    pub async fn bootstrap(cwd: PathBuf) -> Result<Self> {
        let root_tools = Arc::new(crate::tools::RootToolRegistry::built_in());
        Ok(Self {
            runtime: AppRuntime::bootstrap_with_dispatch(cwd, root_tools.clone()).await?,
            tools: root_tools,
        })
    }

    pub fn runtime(&self) -> &AppRuntime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut AppRuntime {
        &mut self.runtime
    }

    pub fn into_runtime(self) -> AppRuntime {
        self.runtime
    }

    pub fn tool_specs(&self) -> Vec<ToolSpec> {
        self.tools.specs()
    }

    pub async fn execute(&mut self, prompt: &str) -> Result<PromptExecution> {
        self.runtime.execute_prompt(prompt).await
    }

    pub async fn user_prompt(&mut self, prompt: &str) -> Result<String> {
        Ok(self.runtime.send_user_prompt(prompt).await?.content)
    }

    pub async fn run_tool(&self, name: &str, input: Value) -> Result<ToolOutput> {
        self.tools.execute(name, self.tool_context(), input).await
    }

    pub async fn list_sessions(&self) -> Result<Vec<SessionSummary>> {
        self.runtime.list_sessions().await
    }

    fn tool_context(&self) -> ToolContext {
        let cwd = self.runtime.session.cwd.clone();
        ToolContext {
            cwd: cwd.clone(),
            workspace_root: cwd.clone(),
            session_dir: self
                .runtime
                .config
                .data_dir
                .join("sessions")
                .join(&self.runtime.session.id),
            config_path: runtime::AppConfig::config_path(&cwd),
            permission_mode: self.runtime.config.permission_mode,
            max_output_chars: self.runtime.config.max_output_chars,
            registered_tools: self.tools.specs(),
        }
    }
}

pub fn module_marker() -> &'static str {
    "QueryEngine"
}
