use anyhow::{Context, Result};
use serde_json::Value;
use std::collections::HashMap;

pub struct RootToolRegistry {
    fallback: ::tools::ToolRegistry,
    root_specs: HashMap<String, ::tools::ToolSpec>,
    aliases: HashMap<String, String>,
    hooks: crate::hooks::HookRegistry,
}

#[async_trait::async_trait]
impl ::tools::ToolDispatch for RootToolRegistry {
    fn tool_specs(&self) -> Vec<::tools::ToolSpec> {
        self.specs()
    }

    fn find_tool_spec(&self, name: &str) -> Option<::tools::ToolSpec> {
        self.find_spec(name)
    }

    async fn dispatch(
        &self,
        name: &str,
        ctx: ::tools::ToolContext,
        input: Value,
    ) -> Result<::tools::ToolOutput> {
        self.execute(name, ctx, input).await
    }
}

impl RootToolRegistry {
    #[must_use]
    pub fn built_in() -> Self {
        let fallback = ::tools::ToolRegistry::built_in();
        let mut root_specs = HashMap::new();
        let mut aliases = HashMap::new();

        for spec in root_owned_specs() {
            let canonical = spec.name.clone();
            aliases.insert(
                crate::tool_modules::shared::normalize_public_name(&canonical),
                canonical.clone(),
            );
            for alias in &spec.alias_names {
                aliases.insert(
                    crate::tool_modules::shared::normalize_public_name(alias),
                    canonical.clone(),
                );
            }
            root_specs.insert(canonical, spec);
        }

        Self {
            fallback,
            root_specs,
            aliases,
            hooks: crate::hooks::HookRegistry::new(),
        }
    }

    pub fn specs(&self) -> Vec<::tools::ToolSpec> {
        let mut merged = self
            .fallback
            .specs()
            .into_iter()
            .map(|spec| (spec.name.clone(), spec))
            .collect::<HashMap<_, _>>();
        for (name, spec) in &self.root_specs {
            merged.insert(name.clone(), spec.clone());
        }
        let mut specs = merged.into_values().collect::<Vec<_>>();
        specs.sort_by(|left, right| left.name.cmp(&right.name));
        specs
    }

    pub fn public_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for spec in self.specs() {
            names.push(spec.name.clone());
            names.extend(spec.alias_names.clone());
        }
        names.sort();
        names.dedup();
        names
    }

    pub fn find_spec(&self, name: &str) -> Option<::tools::ToolSpec> {
        if let Some(canonical) = self.resolve_root_canonical(name) {
            return self.root_specs.get(canonical).cloned();
        }
        self.fallback.find_spec(name)
    }

    pub async fn execute(
        &self,
        name: &str,
        ctx: ::tools::ToolContext,
        input: Value,
    ) -> Result<::tools::ToolOutput> {
        if let Some(canonical) = self.resolve_root_canonical(name).map(str::to_string) {
            let spec = self
                .root_specs
                .get(&canonical)
                .with_context(|| format!("missing root tool spec `{canonical}`"))?;
            crate::tool_modules::shared::enforce_permission(
                spec.required_mode,
                ctx.permission_mode,
                &spec.name,
            )?;

            let hook_ctx = crate::hooks::HookContext {
                phase: crate::hooks::HookPhase::PreToolExecution,
                session_id: "system".to_string(), // Root operations without explicit session
                tool_name: Some(canonical.clone()),
                tool_input: Some(input.clone()),
                tool_output: None,
                permission_mode: ctx.permission_mode.as_str().to_string(),
                cwd: ctx.cwd.clone(),
            };
            let hook_res = self.hooks.run_pre_tool(&hook_ctx)?;
            if !hook_res.proceed {
                return Ok(::tools::ToolOutput {
                    success: false,
                    content: hook_res
                        .deny_reason
                        .unwrap_or_else(|| "Tool execution blocked by hook".to_string()),
                    data: serde_json::json!({}),
                    truncated: false,
                });
            }

            let actual_input = hook_res.modified_input.unwrap_or(input);
            let output = execute_root_owned(&canonical, ctx.clone(), actual_input).await?;
            return Ok(crate::tool_modules::shared::truncate_output(
                output,
                ctx.max_output_chars,
            ));
        }

        let hook_ctx = crate::hooks::HookContext {
            phase: crate::hooks::HookPhase::PreToolExecution,
            session_id: "system".to_string(),
            tool_name: Some(name.to_string()),
            tool_input: Some(input.clone()),
            tool_output: None,
            permission_mode: ctx.permission_mode.as_str().to_string(),
            cwd: ctx.cwd.clone(),
        };
        let hook_res = self.hooks.run_pre_tool(&hook_ctx)?;
        if !hook_res.proceed {
            return Ok(::tools::ToolOutput {
                success: false,
                content: hook_res
                    .deny_reason
                    .unwrap_or_else(|| "Tool execution blocked by hook".to_string()),
                data: serde_json::json!({}),
                truncated: false,
            });
        }

        let actual_input = hook_res.modified_input.unwrap_or(input);
        self.fallback.execute(name, ctx, actual_input).await
    }

    fn resolve_root_canonical(&self, name: &str) -> Option<&str> {
        self.aliases
            .get(&crate::tool_modules::shared::normalize_public_name(name))
            .map(String::as_str)
    }
}

pub fn public_names() -> Vec<String> {
    RootToolRegistry::built_in().public_names()
}

pub fn specs() -> Vec<::tools::ToolSpec> {
    RootToolRegistry::built_in().specs()
}

pub fn module_root() -> &'static str {
    "src/tools"
}

fn root_owned_specs() -> Vec<::tools::ToolSpec> {
    vec![
        crate::tool_modules::config_tool::spec(),
        crate::tool_modules::enter_plan_mode_tool::spec(),
        crate::tool_modules::enter_worktree_tool::spec(),
        crate::tool_modules::exit_plan_mode_tool::spec(),
        crate::tool_modules::exit_worktree_tool::spec(),
        crate::tool_modules::file_edit_tool::spec(),
        crate::tool_modules::file_read_tool::spec(),
        crate::tool_modules::file_write_tool::spec(),
        crate::tool_modules::glob_tool::spec(),
        crate::tool_modules::grep_tool::spec(),
        crate::tool_modules::sleep_tool::spec(),
        crate::tool_modules::synthetic_output_tool::spec(),
        crate::tool_modules::testing_permission_tool::spec(),
        crate::tool_modules::todo_write_tool::spec(),
        crate::tool_modules::tool_search_tool::spec(),
    ]
}

async fn execute_root_owned(
    canonical: &str,
    ctx: ::tools::ToolContext,
    input: Value,
) -> Result<::tools::ToolOutput> {
    match canonical {
        "Config" => crate::tool_modules::config_tool::execute(ctx, input).await,
        "EnterPlanMode" => crate::tool_modules::enter_plan_mode_tool::execute(ctx, input).await,
        "EnterWorktree" => crate::tool_modules::enter_worktree_tool::execute(ctx, input).await,
        "ExitPlanMode" => crate::tool_modules::exit_plan_mode_tool::execute(ctx, input).await,
        "ExitWorktree" => crate::tool_modules::exit_worktree_tool::execute(ctx, input).await,
        "edit_file" => crate::tool_modules::file_edit_tool::execute(ctx, input).await,
        "read_file" => crate::tool_modules::file_read_tool::execute(ctx, input).await,
        "write_file" => crate::tool_modules::file_write_tool::execute(ctx, input).await,
        "glob_search" => crate::tool_modules::glob_tool::execute(ctx, input).await,
        "grep_search" => crate::tool_modules::grep_tool::execute(ctx, input).await,
        "Sleep" => crate::tool_modules::sleep_tool::execute(ctx, input).await,
        "StructuredOutput" => crate::tool_modules::synthetic_output_tool::execute(ctx, input).await,
        "TestingPermission" => {
            crate::tool_modules::testing_permission_tool::execute(ctx, input).await
        }
        "TodoWrite" => crate::tool_modules::todo_write_tool::execute(ctx, input).await,
        "ToolSearch" => crate::tool_modules::tool_search_tool::execute(ctx, input).await,
        other => anyhow::bail!("unknown root-owned tool `{other}`"),
    }
}
