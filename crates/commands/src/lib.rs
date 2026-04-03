use anyhow::{Context, Result, anyhow};
use runtime::AppRuntime;
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;
use tokio::process::Command as TokioCommand;

#[derive(Debug, Clone, Serialize)]
pub struct CommandSpec {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CommandResult {
    pub output: String,
    pub should_exit: bool,
}

pub fn catalog() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: "/help",
            aliases: &["/onboarding"],
            description: "Show available slash commands.",
        },
        CommandSpec {
            name: "/status",
            aliases: &["/statusline"],
            description: "Show session status, model, and usage.",
        },
        CommandSpec {
            name: "/compact",
            aliases: &[],
            description: "Compact the conversation history.",
        },
        CommandSpec {
            name: "/clear",
            aliases: &[],
            description: "Start a fresh session.",
        },
        CommandSpec {
            name: "/model",
            aliases: &["/fast", "/effort", "/good-claude"],
            description: "Show or switch the active model.",
        },
        CommandSpec {
            name: "/permissions",
            aliases: &[],
            description: "Show or switch the permission mode.",
        },
        CommandSpec {
            name: "/config",
            aliases: &[
                "/env",
                "/privacy-settings",
                "/mock-limits",
                "/rate-limit-options",
            ],
            description: "Show or mutate config values.",
        },
        CommandSpec {
            name: "/cost",
            aliases: &[],
            description: "Show token accounting for the active session.",
        },
        CommandSpec {
            name: "/memory",
            aliases: &[],
            description: "Show or add durable session notes.",
        },
        CommandSpec {
            name: "/diff",
            aliases: &[
                "/review",
                "/issue",
                "/pr_comments",
                "/security-review",
                "/autofix-pr",
            ],
            description: "Show git diff stats for the current working tree.",
        },
        CommandSpec {
            name: "/export",
            aliases: &["/share", "/copy"],
            description: "Export the current session to a file.",
        },
        CommandSpec {
            name: "/session",
            aliases: &["/resume", "/sessions"],
            description: "List or resume sessions.",
        },
        CommandSpec {
            name: "/version",
            aliases: &["/release-notes", "/upgrade"],
            description: "Show build version information.",
        },
        CommandSpec {
            name: "/doctor",
            aliases: &["/terminalSetup"],
            description: "Print runtime diagnostics.",
        },
        CommandSpec {
            name: "/login",
            aliases: &["/oauth-refresh"],
            description: "Record local auth from environment variables.",
        },
        CommandSpec {
            name: "/logout",
            aliases: &[],
            description: "Clear locally recorded auth metadata.",
        },
        CommandSpec {
            name: "/skills",
            aliases: &[],
            description: "List installed project skills.",
        },
        CommandSpec {
            name: "/add-dir",
            aliases: &[],
            description: "Resolve and register an additional workspace directory.",
        },
        CommandSpec {
            name: "/backfill-sessions",
            aliases: &[],
            description: "Persist the current session and refresh session listings.",
        },
        CommandSpec {
            name: "/branch",
            aliases: &[],
            description: "Show the current git branch.",
        },
        CommandSpec {
            name: "/break-cache",
            aliases: &[],
            description: "Clear the local clawcode cache directory.",
        },
        CommandSpec {
            name: "/commit",
            aliases: &[],
            description: "Show the most recent git commit.",
        },
        CommandSpec {
            name: "/commit-push-pr",
            aliases: &[],
            description: "Show git readiness for commit/push/PR flow.",
        },
        CommandSpec {
            name: "/debug-tool-call",
            aliases: &["/ant-trace"],
            description: "Inspect a specific registered tool definition.",
        },
        CommandSpec {
            name: "/feedback",
            aliases: &[],
            description: "Append a feedback note to the local feedback log.",
        },
        CommandSpec {
            name: "/files",
            aliases: &[],
            description: "List files matching a workspace glob.",
        },
        CommandSpec {
            name: "/heapdump",
            aliases: &["/bughunter", "/perf-issue"],
            description: "Show a lightweight runtime heap and session snapshot.",
        },
        CommandSpec {
            name: "/init-verifiers",
            aliases: &[],
            description: "Create a local verifier scaffold directory.",
        },
        CommandSpec {
            name: "/install",
            aliases: &[],
            description: "Initialize local clawcode configuration.",
        },
        CommandSpec {
            name: "/tools",
            aliases: &[],
            description: "List built-in tool specs.",
        },
        CommandSpec {
            name: "/mcp",
            aliases: &[],
            description: "Inspect local MCP resources.",
        },
        CommandSpec {
            name: "/plugin",
            aliases: &[
                "/hooks",
                "/reload-plugins",
                "/install-github-app",
                "/install-slack-app",
                "/createMovedToPluginCommand",
            ],
            description: "Show built-in plugin and audit log status.",
        },
        CommandSpec {
            name: "/tasks",
            aliases: &["/agents"],
            description: "Inspect task orchestration state.",
        },
        CommandSpec {
            name: "/voice",
            aliases: &[],
            description: "Show voice transcription capability status.",
        },
        CommandSpec {
            name: "/vim",
            aliases: &["/keybindings"],
            description: "Show modal editing compatibility state.",
        },
        CommandSpec {
            name: "/bridge",
            aliases: &["/bridge-kick", "/desktop", "/mobile", "/ide", "/chrome"],
            description: "Show bridge integration status.",
        },
        CommandSpec {
            name: "/remote-env",
            aliases: &[],
            description: "Show remote queue environment status.",
        },
        CommandSpec {
            name: "/remote-setup",
            aliases: &[],
            description: "Create remote queue directories and report readiness.",
        },
        CommandSpec {
            name: "/theme",
            aliases: &["/color"],
            description: "Show the active TUI theme configuration.",
        },
        CommandSpec {
            name: "/output-style",
            aliases: &[],
            description: "Show supported output styles.",
        },
        CommandSpec {
            name: "/passes",
            aliases: &[],
            description: "Show supported execution passes.",
        },
        CommandSpec {
            name: "/sandbox-toggle",
            aliases: &[],
            description: "Toggle between workspace-write and danger-full-access.",
        },
        CommandSpec {
            name: "/context",
            aliases: &["/ctx_viz"],
            description: "Show condensed session context details.",
        },
        CommandSpec {
            name: "/summary",
            aliases: &[
                "/brief",
                "/insights",
                "/thinkback",
                "/thinkback-play",
                "/advisor",
                "/btw",
            ],
            description: "Show a compact session summary.",
        },
        CommandSpec {
            name: "/stats",
            aliases: &["/extra-usage"],
            description: "Show session usage statistics.",
        },
        CommandSpec {
            name: "/rename",
            aliases: &[],
            description: "Export the current session using a custom file stem.",
        },
        CommandSpec {
            name: "/reset-limits",
            aliases: &[],
            description: "Reset max_output_chars to the default limit.",
        },
        CommandSpec {
            name: "/rewind",
            aliases: &[],
            description: "Drop the most recent assistant/user messages from the session.",
        },
        CommandSpec {
            name: "/stickers",
            aliases: &[],
            description: "List built-in status stickers.",
        },
        CommandSpec {
            name: "/tag",
            aliases: &[],
            description: "Record a session tag in durable memory.",
        },
        CommandSpec {
            name: "/teleport",
            aliases: &[],
            description: "Resume a session by id using a teleport-style alias.",
        },
        CommandSpec {
            name: "/usage",
            aliases: &[],
            description: "Show session token usage.",
        },
        CommandSpec {
            name: "/plan",
            aliases: &["/ultraplan"],
            description: "Toggle plan mode on or off.",
        },
        CommandSpec {
            name: "/worktree",
            aliases: &[],
            description: "Toggle worktree mode on or off.",
        },
        CommandSpec {
            name: "/exit",
            aliases: &[],
            description: "Exit the TUI.",
        },
    ]
}

pub fn public_names() -> Vec<String> {
    let mut names = Vec::new();
    for spec in catalog() {
        names.push(spec.name.trim_start_matches('/').to_string());
        names.extend(
            spec.aliases
                .iter()
                .map(|alias| alias.trim_start_matches('/').to_string()),
        );
    }
    names.sort();
    names.dedup();
    names
}

pub async fn dispatch(runtime: &mut AppRuntime, input: &str) -> Result<CommandResult> {
    let trimmed = input.trim();
    let mut parts = trimmed.split_whitespace();
    let raw_command = parts.next().unwrap_or("/help");
    let command = canonical_command(raw_command);
    let rest = parts.collect::<Vec<_>>();

    match command {
        "/help" => Ok(CommandResult {
            output: catalog()
                .into_iter()
                .map(|spec| {
                    let aliases = if spec.aliases.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", spec.aliases.join(", "))
                    };
                    format!("{:<14} {}{}", spec.name, spec.description, aliases)
                })
                .collect::<Vec<_>>()
                .join("\n"),
            should_exit: false,
        }),
        "/status" => Ok(json_output(runtime.status_report())?),
        "/compact" => Ok(json_output(runtime.compact_session().await?)?),
        "/clear" => Ok(CommandResult {
            output: format!("cleared session {}", runtime.clear_session().await?),
            should_exit: false,
        }),
        "/model" => handle_model(runtime, &rest).await,
        "/permissions" => handle_permissions(runtime, &rest).await,
        "/config" => handle_config(runtime, &rest).await,
        "/cost" => Ok(json_output(runtime.usage_report())?),
        "/memory" => handle_memory(runtime, &rest).await,
        "/diff" => Ok(CommandResult {
            output: runtime.review_diff().await?,
            should_exit: false,
        }),
        "/export" => handle_export(runtime, &rest).await,
        "/session" => handle_session(runtime, &rest).await,
        "/version" => Ok(json_output(runtime.version_report())?),
        "/doctor" => Ok(json_output(runtime.doctor_report().await?)?),
        "/login" => handle_login(runtime).await,
        "/logout" => handle_logout(runtime).await,
        "/skills" => Ok(CommandResult {
            output: runtime.run_tool("Skill", json!({})).await?.content,
            should_exit: false,
        }),
        "/add-dir" => handle_add_dir(runtime, &rest).await,
        "/backfill-sessions" => handle_backfill_sessions(runtime).await,
        "/branch" => handle_branch(runtime).await,
        "/break-cache" => handle_break_cache(runtime).await,
        "/commit" => handle_commit(runtime).await,
        "/commit-push-pr" => handle_commit_push_pr(runtime).await,
        "/debug-tool-call" => handle_debug_tool_call(runtime, &rest).await,
        "/feedback" => handle_feedback(runtime, &rest).await,
        "/files" => handle_files(runtime, &rest).await,
        "/heapdump" => Ok(json_output(heapdump_report(runtime))?),
        "/init-verifiers" => handle_init_verifiers(runtime).await,
        "/install" => handle_install(runtime).await,
        "/tools" => Ok(CommandResult {
            output: serde_json::to_string_pretty(&runtime.tool_specs())?,
            should_exit: false,
        }),
        "/mcp" => Ok(json_output(runtime.mcp_report().await?)?),
        "/plugin" => Ok(json_output(plugin_report(runtime).await?)?),
        "/tasks" => Ok(CommandResult {
            output: runtime.run_tool("TaskList", json!({})).await?.content,
            should_exit: false,
        }),
        "/voice" => Ok(json_output(voice_report(runtime))?),
        "/vim" => Ok(json_output(vim_report(runtime))?),
        "/bridge" => Ok(json_output(bridge_report(runtime))?),
        "/remote-env" => Ok(json_output(remote_report(runtime).await?)?),
        "/remote-setup" => Ok(json_output(remote_setup(runtime).await?)?),
        "/theme" => Ok(json_output(theme_report(runtime))?),
        "/output-style" => Ok(json_output(output_style_report())?),
        "/passes" => Ok(json_output(passes_report(runtime))?),
        "/sandbox-toggle" => handle_sandbox_toggle(runtime, &rest).await,
        "/context" => Ok(json_output(context_report(runtime))?),
        "/summary" => Ok(json_output(summary_report(runtime).await?)?),
        "/rename" => handle_rename(runtime, &rest).await,
        "/reset-limits" => handle_reset_limits(runtime).await,
        "/rewind" => handle_rewind(runtime, &rest).await,
        "/stickers" => Ok(json_output(stickers_report())?),
        "/tag" => handle_tag(runtime, &rest).await,
        "/teleport" => handle_teleport(runtime, &rest).await,
        "/stats" | "/usage" => Ok(json_output(runtime.usage_report())?),
        "/plan" => Ok(toggle(runtime, rest.first().copied(), true)),
        "/worktree" => Ok(toggle(runtime, rest.first().copied(), false)),
        "/exit" => Ok(CommandResult {
            output: "bye".to_string(),
            should_exit: true,
        }),
        _ => Err(anyhow!("unknown slash command `{raw_command}`")),
    }
}

fn canonical_command(raw: &str) -> &str {
    match raw {
        "/onboarding" => "/help",
        "/review" | "/autofix-pr" => "/diff",
        "/issue" | "/pr_comments" | "/security-review" => "/diff",
        "/resume" | "/sessions" => "/session",
        "/statusline" => "/status",
        "/env" | "/privacy-settings" | "/mock-limits" | "/rate-limit-options" => "/config",
        "/share" | "/copy" => "/export",
        "/release-notes" | "/upgrade" => "/version",
        "/terminalSetup" => "/doctor",
        "/oauth-refresh" => "/login",
        "/hooks"
        | "/reload-plugins"
        | "/install-github-app"
        | "/install-slack-app"
        | "/createMovedToPluginCommand" => "/plugin",
        "/agents" => "/tasks",
        "/keybindings" => "/vim",
        "/bridge-kick" | "/desktop" | "/mobile" | "/ide" | "/chrome" => "/bridge",
        "/color" => "/theme",
        "/ctx_viz" => "/context",
        "/brief" | "/insights" | "/thinkback" | "/thinkback-play" => "/summary",
        "/extra-usage" => "/stats",
        "/ultraplan" => "/plan",
        "/fast" | "/effort" | "/good-claude" => "/model",
        "/advisor" | "/btw" => "/summary",
        "/bughunter" | "/perf-issue" => "/heapdump",
        other => other,
    }
}

fn json_output(value: serde_json::Value) -> Result<CommandResult> {
    Ok(CommandResult {
        output: serde_json::to_string_pretty(&value)?,
        should_exit: false,
    })
}

async fn handle_config(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    if rest.is_empty() {
        return Ok(CommandResult {
            output: toml::to_string_pretty(&runtime.config)?,
            should_exit: false,
        });
    }
    if rest.len() < 2 {
        return Err(anyhow!("usage: /config <key> <value>"));
    }
    runtime.configure(rest[0], &rest[1..].join(" ")).await?;
    Ok(CommandResult {
        output: format!("updated {}", rest[0]),
        should_exit: false,
    })
}

async fn handle_model(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    if rest.is_empty() {
        return Ok(CommandResult {
            output: runtime.config.provider.model.clone(),
            should_exit: false,
        });
    }
    runtime.configure("model", &rest.join(" ")).await?;
    Ok(CommandResult {
        output: format!("model -> {}", runtime.config.provider.model),
        should_exit: false,
    })
}

async fn handle_permissions(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    if rest.is_empty() {
        return json_output(runtime.permissions_report());
    }
    runtime.configure("permission_mode", rest[0]).await?;
    Ok(CommandResult {
        output: format!("permission mode -> {}", rest[0]),
        should_exit: false,
    })
}

async fn handle_memory(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    if rest.is_empty() {
        return Ok(CommandResult {
            output: runtime.memories().join("\n"),
            should_exit: false,
        });
    }
    match rest[0] {
        "add" => {
            let text = rest
                .get(1..)
                .context("usage: /memory add <text>")?
                .join(" ");
            runtime.add_memory(text);
            runtime.save_session().await?;
            Ok(CommandResult {
                output: "memory added".to_string(),
                should_exit: false,
            })
        }
        _ => Err(anyhow!("usage: /memory [add <text>]")),
    }
}

async fn handle_export(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let path = rest.first().map(PathBuf::from);
    let exported = runtime.export_session(path).await?;
    Ok(CommandResult {
        output: format!("{}", exported.display()),
        should_exit: false,
    })
}

async fn handle_files(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let pattern = rest.first().copied().unwrap_or("**/*");
    Ok(CommandResult {
        output: runtime
            .run_tool("glob_search", json!({"pattern": pattern}))
            .await?
            .content,
        should_exit: false,
    })
}

async fn handle_session(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    if rest.is_empty() || matches!(rest.first(), Some(&"list")) {
        return json_output(runtime.session_report().await?);
    }
    let session_id = rest[0];
    runtime.resume_session(session_id).await?;
    Ok(CommandResult {
        output: format!("resumed {}", session_id),
        should_exit: false,
    })
}

fn toggle(runtime: &mut AppRuntime, mode: Option<&str>, plan: bool) -> CommandResult {
    let enabled = matches!(mode.unwrap_or("on"), "on" | "true" | "1");
    if plan {
        runtime.set_plan_mode(enabled);
    } else {
        runtime.set_worktree_mode(enabled);
    }
    CommandResult {
        output: format!(
            "{} mode {}",
            if plan { "plan" } else { "worktree" },
            if enabled { "enabled" } else { "disabled" }
        ),
        should_exit: false,
    }
}

async fn handle_login(runtime: &mut AppRuntime) -> Result<CommandResult> {
    let source = if std::env::var("ANTHROPIC_API_KEY").is_ok() {
        Some("ANTHROPIC_API_KEY")
    } else if std::env::var("OPENAI_API_KEY").is_ok() {
        Some("OPENAI_API_KEY")
    } else {
        runtime
            .config
            .provider
            .api_key_env
            .as_deref()
            .and_then(|name| {
                if std::env::var(name).is_ok() {
                    Some(name)
                } else {
                    None
                }
            })
    }
    .context("set an auth env var before using /login")?;

    let path = runtime.config.data_dir.join("auth.json");
    tokio::fs::create_dir_all(&runtime.config.data_dir).await?;
    tokio::fs::write(
        &path,
        serde_json::to_string_pretty(&json!({
            "provider_kind": runtime.config.provider.kind,
            "model": runtime.config.provider.model,
            "source_env": source,
        }))?,
    )
    .await?;

    Ok(CommandResult {
        output: format!("recorded auth metadata at {}", path.display()),
        should_exit: false,
    })
}

async fn handle_logout(runtime: &mut AppRuntime) -> Result<CommandResult> {
    let path = runtime.config.data_dir.join("auth.json");
    let existed = path.exists();
    if existed {
        tokio::fs::remove_file(&path).await?;
    }
    Ok(CommandResult {
        output: if existed {
            format!("removed {}", path.display())
        } else {
            format!("no auth metadata at {}", path.display())
        },
        should_exit: false,
    })
}

async fn handle_add_dir(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let raw = rest.first().context("usage: /add-dir <path>")?;
    let candidate = if PathBuf::from(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        runtime.config.cwd.join(raw)
    };
    let canonical = candidate.canonicalize()?;
    Ok(CommandResult {
        output: canonical.display().to_string(),
        should_exit: false,
    })
}

async fn handle_backfill_sessions(runtime: &mut AppRuntime) -> Result<CommandResult> {
    runtime.save_session().await?;
    Ok(CommandResult {
        output: format!("saved session {}", runtime.session.id),
        should_exit: false,
    })
}

async fn handle_branch(runtime: &mut AppRuntime) -> Result<CommandResult> {
    Ok(CommandResult {
        output: git_output(&runtime.config.cwd, &["rev-parse", "--abbrev-ref", "HEAD"]).await?,
        should_exit: false,
    })
}

async fn handle_break_cache(runtime: &mut AppRuntime) -> Result<CommandResult> {
    let cache_dir = runtime.config.data_dir.join("cache");
    let existed = cache_dir.exists();
    if existed {
        tokio::fs::remove_dir_all(&cache_dir).await?;
    }
    Ok(CommandResult {
        output: if existed {
            format!("cleared {}", cache_dir.display())
        } else {
            format!("no cache at {}", cache_dir.display())
        },
        should_exit: false,
    })
}

async fn handle_commit(runtime: &mut AppRuntime) -> Result<CommandResult> {
    Ok(CommandResult {
        output: git_output(&runtime.config.cwd, &["log", "-1", "--oneline"]).await?,
        should_exit: false,
    })
}

async fn handle_commit_push_pr(runtime: &mut AppRuntime) -> Result<CommandResult> {
    let branch = git_output(&runtime.config.cwd, &["rev-parse", "--abbrev-ref", "HEAD"]).await?;
    let status = git_output(&runtime.config.cwd, &["status", "--short"]).await?;
    Ok(CommandResult {
        output: format!("branch: {}\nstatus:\n{}", branch.trim(), status),
        should_exit: false,
    })
}

async fn handle_debug_tool_call(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    if let Some(name) = rest.first() {
        let spec = runtime
            .tool_specs()
            .into_iter()
            .find(|spec| {
                spec.name.eq_ignore_ascii_case(name)
                    || spec
                        .alias_names
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(name))
            })
            .with_context(|| format!("tool `{name}` not found"))?;
        return Ok(CommandResult {
            output: serde_json::to_string_pretty(&spec)?,
            should_exit: false,
        });
    }
    Ok(CommandResult {
        output: serde_json::to_string_pretty(&runtime.tool_specs())?,
        should_exit: false,
    })
}

async fn handle_feedback(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let text = rest.join(" ");
    if text.trim().is_empty() {
        return Err(anyhow!("usage: /feedback <text>"));
    }
    let path = runtime.config.data_dir.join("feedback.log");
    tokio::fs::create_dir_all(&runtime.config.data_dir).await?;
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .await?;
    use tokio::io::AsyncWriteExt;
    file.write_all(format!("{}\t{}\n", runtime.session.id, text.trim()).as_bytes())
        .await?;
    Ok(CommandResult {
        output: format!("saved feedback to {}", path.display()),
        should_exit: false,
    })
}

async fn handle_init_verifiers(runtime: &mut AppRuntime) -> Result<CommandResult> {
    let dir = runtime.config.cwd.join(".claw/verifiers");
    tokio::fs::create_dir_all(&dir).await?;
    let readme = dir.join("README.md");
    if !readme.exists() {
        tokio::fs::write(
            &readme,
            "# Verifiers\n\nPlace local verification scripts here.\n",
        )
        .await?;
    }
    Ok(CommandResult {
        output: dir.display().to_string(),
        should_exit: false,
    })
}

async fn handle_install(runtime: &mut AppRuntime) -> Result<CommandResult> {
    runtime.persist_config().await?;
    Ok(CommandResult {
        output: runtime::AppConfig::config_path(&runtime.config.cwd)
            .display()
            .to_string(),
        should_exit: false,
    })
}

async fn handle_rename(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let stem = rest.first().context("usage: /rename <name>")?;
    let sanitized = stem
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>();
    let path = runtime
        .export_session(Some(
            runtime.config.cwd.join(format!("{sanitized}.session.json")),
        ))
        .await?;
    Ok(CommandResult {
        output: path.display().to_string(),
        should_exit: false,
    })
}

async fn handle_reset_limits(runtime: &mut AppRuntime) -> Result<CommandResult> {
    runtime.configure("max_output_chars", "12000").await?;
    Ok(CommandResult {
        output: "max_output_chars -> 12000".to_string(),
        should_exit: false,
    })
}

async fn handle_rewind(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let count = rest
        .first()
        .map(|value| value.parse::<usize>())
        .transpose()?
        .unwrap_or(2);
    let new_len = runtime.session.messages.len().saturating_sub(count);
    runtime.session.messages.truncate(new_len);
    runtime.save_session().await?;
    Ok(CommandResult {
        output: format!("rewound session to {} messages", new_len),
        should_exit: false,
    })
}

async fn handle_tag(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let tag = rest.join(" ");
    if tag.trim().is_empty() {
        return Err(anyhow!("usage: /tag <text>"));
    }
    runtime.add_memory(format!("tag:{}", tag.trim()));
    runtime.save_session().await?;
    Ok(CommandResult {
        output: format!("tagged session with {}", tag.trim()),
        should_exit: false,
    })
}

async fn handle_teleport(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let session_id = rest.first().context("usage: /teleport <session-id>")?;
    runtime.resume_session(session_id).await?;
    Ok(CommandResult {
        output: format!("teleported to {}", session_id),
        should_exit: false,
    })
}

async fn plugin_report(runtime: &AppRuntime) -> Result<serde_json::Value> {
    let dir = runtime.config.data_dir.join("plugin-events");
    tokio::fs::create_dir_all(&dir).await?;
    let mut count = 0usize;
    let mut entries = tokio::fs::read_dir(&dir).await?;
    while entries.next_entry().await?.is_some() {
        count += 1;
    }
    Ok(json!({
        "plugin_system": "built-in audit log",
        "plugin_event_dir": dir,
        "log_files": count,
    }))
}

fn voice_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "voice_enabled": true,
        "openai_api_key_present": std::env::var("OPENAI_API_KEY").is_ok(),
        "accepted_text_extensions": ["txt", "md"],
        "workspace": runtime.config.cwd,
    })
}

fn vim_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "vim_mode": false,
        "input_backend": "crossterm",
        "session_id": runtime.session.id,
    })
}

fn bridge_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "bridge_mode": "in-process",
        "available": true,
        "session_id": runtime.session.id,
    })
}

async fn remote_report(runtime: &AppRuntime) -> Result<serde_json::Value> {
    let path = runtime.config.data_dir.join("remote-queue.jsonl");
    let count = match tokio::fs::read_to_string(&path).await {
        Ok(body) => body.lines().filter(|line| !line.trim().is_empty()).count(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.into()),
    };
    Ok(json!({
        "remote_queue_path": path,
        "pending_jobs": count,
    }))
}

async fn remote_setup(runtime: &AppRuntime) -> Result<serde_json::Value> {
    tokio::fs::create_dir_all(&runtime.config.data_dir).await?;
    remote_report(runtime).await
}

fn theme_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "theme": "default",
        "workspace": runtime.config.cwd,
        "supported_themes": ["default"],
    })
}

fn output_style_report() -> serde_json::Value {
    json!({
        "default_output_style": "text",
        "supported_output_styles": ["text", "json"],
    })
}

fn heapdump_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "messages": runtime.session.messages.len(),
        "memory_entries": runtime.memories().len(),
        "tool_specs": runtime.tool_specs().len(),
        "session_id": runtime.session.id,
    })
}

fn passes_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "supported_passes": ["prompt", "tool_loop", "compact", "resume", "review"],
        "plan_mode": runtime.session.plan_mode,
        "worktree_mode": runtime.session.worktree_mode,
    })
}

fn stickers_report() -> serde_json::Value {
    json!({
        "stickers": ["ready", "blocked", "reviewing", "shipping"],
    })
}

async fn handle_sandbox_toggle(runtime: &mut AppRuntime, rest: &[&str]) -> Result<CommandResult> {
    let target = match rest.first().copied().unwrap_or("toggle") {
        "toggle" => {
            if runtime.permissions_report()["permission_mode"] == "workspace-write" {
                "danger-full-access"
            } else {
                "workspace-write"
            }
        }
        "on" | "danger-full-access" => "danger-full-access",
        "off" | "workspace-write" | "default" => "workspace-write",
        "read-only" | "read_only" => "read-only",
        other => other,
    };
    runtime.configure("permission_mode", target).await?;
    Ok(CommandResult {
        output: format!("sandbox mode -> {}", target),
        should_exit: false,
    })
}

fn context_report(runtime: &AppRuntime) -> serde_json::Value {
    json!({
        "cwd": runtime.config.cwd,
        "message_count": runtime.session.messages.len(),
        "memory_entries": runtime.memories().len(),
        "plan_mode": runtime.session.plan_mode,
        "worktree_mode": runtime.session.worktree_mode,
    })
}

async fn summary_report(runtime: &AppRuntime) -> Result<serde_json::Value> {
    Ok(json!({
        "status": runtime.status_report(),
        "usage": runtime.usage_report(),
        "sessions": runtime.list_sessions().await?.len(),
    }))
}

async fn git_output(cwd: &PathBuf, args: &[&str]) -> Result<String> {
    let output = TokioCommand::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .await
        .with_context(|| format!("failed to run git {}", args.join(" ")))?;
    if !output.status.success() {
        return Err(anyhow!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}
