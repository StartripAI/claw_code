use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

pub fn module_names() -> &'static [&'static str] {
    &[
        "notifs",
        "toolPermission",
        "preToolExecution",
        "postToolExecution",
    ]
}

pub fn permission_modes() -> &'static [&'static str] {
    &["read-only", "workspace-write", "danger-full-access"]
}

// ─── Hook types ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookPhase {
    PreToolExecution,
    PostToolExecution,
    PrePrompt,
    PostResponse,
    SessionStart,
    SessionEnd,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookContext {
    pub phase: HookPhase,
    pub session_id: String,
    pub tool_name: Option<String>,
    pub tool_input: Option<Value>,
    pub tool_output: Option<Value>,
    pub permission_mode: String,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookResult {
    pub proceed: bool,
    pub modified_input: Option<Value>,
    pub deny_reason: Option<String>,
    pub metadata: Value,
}

impl Default for HookResult {
    fn default() -> Self {
        Self {
            proceed: true,
            modified_input: None,
            deny_reason: None,
            metadata: json!({}),
        }
    }
}

// ─── Tool permission hook ────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPermissionRule {
    pub tool_pattern: String,
    pub action: PermissionAction,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionAction {
    Allow,
    Deny,
    Prompt,
}

pub struct ToolPermissionHook {
    rules: Vec<ToolPermissionRule>,
    #[allow(dead_code)]
    always_allow: HashMap<String, bool>,
}

impl ToolPermissionHook {
    pub fn new() -> Self {
        Self {
            rules: Vec::new(),
            always_allow: HashMap::new(),
        }
    }

    pub fn add_rule(&mut self, rule: ToolPermissionRule) {
        self.rules.push(rule);
    }

    pub fn check(&self, tool_name: &str, _ctx: &HookContext) -> HookResult {
        for rule in &self.rules {
            if matches_pattern(&rule.tool_pattern, tool_name) {
                return match rule.action {
                    PermissionAction::Allow => HookResult::default(),
                    PermissionAction::Deny => HookResult {
                        proceed: false,
                        deny_reason: rule.reason.clone().or_else(|| {
                            Some(format!("tool `{}` is denied by permission rule", tool_name))
                        }),
                        ..HookResult::default()
                    },
                    PermissionAction::Prompt => HookResult {
                        proceed: true,
                        metadata: json!({"requires_confirmation": true}),
                        ..HookResult::default()
                    },
                };
            }
        }
        HookResult::default()
    }
}

impl Default for ToolPermissionHook {
    fn default() -> Self {
        Self::new()
    }
}

// ─── Hook registry ──────────────────────────────────────────────────

#[allow(clippy::type_complexity)]
pub struct HookRegistry {
    pub tool_permission: ToolPermissionHook,
    pre_tool_hooks: Vec<Box<dyn Fn(&HookContext) -> HookResult + Send + Sync>>,
    post_tool_hooks: Vec<Box<dyn Fn(&HookContext) -> HookResult + Send + Sync>>,
}

impl HookRegistry {
    pub fn new() -> Self {
        Self {
            tool_permission: ToolPermissionHook::new(),
            pre_tool_hooks: Vec::new(),
            post_tool_hooks: Vec::new(),
        }
    }

    pub fn add_pre_tool_hook(
        &mut self,
        hook: Box<dyn Fn(&HookContext) -> HookResult + Send + Sync>,
    ) {
        self.pre_tool_hooks.push(hook);
    }

    pub fn add_post_tool_hook(
        &mut self,
        hook: Box<dyn Fn(&HookContext) -> HookResult + Send + Sync>,
    ) {
        self.post_tool_hooks.push(hook);
    }

    pub fn run_pre_tool(&self, ctx: &HookContext) -> Result<HookResult> {
        // Check tool permission first
        let perm_result = self
            .tool_permission
            .check(ctx.tool_name.as_deref().unwrap_or("unknown"), ctx);
        if !perm_result.proceed {
            return Ok(perm_result);
        }

        // Run custom pre-tool hooks
        for hook in &self.pre_tool_hooks {
            let result = hook(ctx);
            if !result.proceed {
                return Ok(result);
            }
        }

        Ok(HookResult::default())
    }

    pub fn run_post_tool(&self, ctx: &HookContext) -> Result<HookResult> {
        for hook in &self.post_tool_hooks {
            let result = hook(ctx);
            if !result.proceed {
                return Ok(result);
            }
        }
        Ok(HookResult::default())
    }
}

impl Default for HookRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ─── Helper ─────────────────────────────────────────────────────────

fn matches_pattern(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    let lower_name = name.to_ascii_lowercase();
    if pattern.ends_with('*') {
        let prefix = pattern.trim_end_matches('*').to_ascii_lowercase();
        return lower_name.starts_with(&prefix);
    }
    if pattern.starts_with('*') {
        let suffix = pattern.trim_start_matches('*').to_ascii_lowercase();
        return lower_name.ends_with(&suffix);
    }
    pattern.eq_ignore_ascii_case(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_matching_works() {
        assert!(matches_pattern("*", "anything"));
        assert!(matches_pattern("Bash*", "BashTool"));
        assert!(matches_pattern("bash*", "BashTool")); // case-insensitive prefix
        assert!(matches_pattern("bash", "bash"));
        assert!(matches_pattern("bash", "Bash")); // case-insensitive exact
        assert!(matches_pattern("*Tool", "BashTool")); // suffix match
        assert!(matches_pattern("*tool", "BashTool")); // case-insensitive suffix
        assert!(!matches_pattern("xyz", "BashTool")); // no match
    }

    #[test]
    fn tool_permission_hook_denies() {
        let mut hook = ToolPermissionHook::new();
        hook.add_rule(ToolPermissionRule {
            tool_pattern: "dangerous_tool".to_string(),
            action: PermissionAction::Deny,
            reason: Some("too dangerous".to_string()),
        });
        let ctx = HookContext {
            phase: HookPhase::PreToolExecution,
            session_id: "test".to_string(),
            tool_name: Some("dangerous_tool".to_string()),
            tool_input: None,
            tool_output: None,
            permission_mode: "danger-full-access".to_string(),
            cwd: PathBuf::from("/tmp"),
        };
        let result = hook.check("dangerous_tool", &ctx);
        assert!(!result.proceed);
        assert_eq!(result.deny_reason.as_deref(), Some("too dangerous"));
    }

    #[test]
    fn hook_registry_allows_by_default() {
        let registry = HookRegistry::new();
        let ctx = HookContext {
            phase: HookPhase::PreToolExecution,
            session_id: "test".to_string(),
            tool_name: Some("read_file".to_string()),
            tool_input: None,
            tool_output: None,
            permission_mode: "read-only".to_string(),
            cwd: PathBuf::from("/tmp"),
        };
        let result = registry.run_pre_tool(&ctx).unwrap();
        assert!(result.proceed);
    }
}
