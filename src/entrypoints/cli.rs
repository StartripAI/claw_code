use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use clap::{Parser, Subcommand, ValueEnum};
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use lsp::WorkspaceIndexer;
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use serde_json::{Value, json};
use std::{io, path::PathBuf, time::Duration};
use tokio::process::Command as TokioCommand;
use tools::PermissionMode;

use crate::{commands, query_engine::QueryEngine};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Debug, Parser)]
#[command(name = "claw", version, about = "Clean-room Rust harness runtime")]
struct Cli {
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    permission_mode: Option<String>,
    #[arg(long)]
    dangerously_skip_permissions: bool,
    #[arg(long = "allowedTools")]
    allowed_tools: Option<String>,
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    output_format: OutputFormat,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(alias = "chat")]
    Prompt {
        text: Vec<String>,
    },
    Login,
    Logout,
    Init,
    Doctor,
    #[command(name = "self-update")]
    SelfUpdate,
    Sessions,
    Serve {
        #[arg(long, default_value = "127.0.0.1:4118")]
        addr: String,
    },
    Voice {
        path: String,
    },
    Index {
        query: Option<String>,
    },
    Remote {
        prompt: Vec<String>,
    },
}

pub async fn run_from_env() -> Result<()> {
    let cli = Cli::parse();
    run_cli(cli).await
}

pub fn public_cli_commands() -> Vec<String> {
    let mut names = vec![
        "prompt".to_string(),
        "login".to_string(),
        "logout".to_string(),
        "init".to_string(),
        "doctor".to_string(),
        "self-update".to_string(),
        "sessions".to_string(),
        "serve".to_string(),
        "voice".to_string(),
        "index".to_string(),
        "remote".to_string(),
        "tui".to_string(),
    ];
    names.sort();
    names.dedup();
    names
}

pub fn preview() -> Value {
    json!({
        "banner": crate::cli::print::banner(),
        "commands": public_cli_commands(),
        "output_styles": crate::output_styles::names(),
    })
}

async fn run_cli(cli: Cli) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let mut engine = QueryEngine::bootstrap(cwd.clone()).await?;
    apply_runtime_overrides(engine.runtime_mut(), &cli)?;

    match cli.command {
        Some(Command::Prompt { text }) => {
            let prompt = join_required_text("prompt", text)?;
            let output = if prompt.starts_with('/') {
                commands::dispatch(&mut engine, &prompt).await?.output
            } else {
                crate::entrypoints::repl::prompt(&mut engine, &prompt).await?
            };
            emit(
                cli.output_format,
                &output,
                json!({
                    "command": "prompt",
                    "prompt": prompt,
                    "output": output,
                    "session_id": engine.runtime().session.id,
                }),
            )?;
        }
        Some(Command::Login) => {
            let value = login(engine.runtime()).await?;
            emit(cli.output_format, "credentials recorded", value)?;
        }
        Some(Command::Logout) => {
            let value = logout(engine.runtime()).await?;
            emit(cli.output_format, "credentials cleared", value)?;
        }
        Some(Command::Init) => {
            let value = init_workspace(engine.runtime()).await?;
            emit(cli.output_format, "workspace initialized", value)?;
        }
        Some(Command::Doctor) => {
            let value = doctor_report(engine.runtime(), cli.allowed_tools.as_deref());
            emit(
                cli.output_format,
                &serde_json::to_string_pretty(&value)?,
                value,
            )?;
        }
        Some(Command::SelfUpdate) => {
            let value = self_update(&cwd).await?;
            emit(
                cli.output_format,
                "rebuilt release binary from local source",
                value,
            )?;
        }
        Some(Command::Sessions) => {
            let sessions = engine.list_sessions().await?;
            let text = sessions
                .iter()
                .map(|session| format!("{} {} {}", session.id, session.updated_at, session.preview))
                .collect::<Vec<_>>()
                .join("\n");
            emit(cli.output_format, &text, serde_json::to_value(&sessions)?)?;
        }
        Some(Command::Serve { addr }) => {
            crate::entrypoints::server::serve(&addr, engine.into_runtime()).await?;
        }
        Some(Command::Voice { path }) => {
            let value = crate::entrypoints::voice::transcribe(path).await?;
            let text = value["text"].as_str().unwrap_or_default().to_string();
            emit(cli.output_format, &text, value)?;
        }
        Some(Command::Index { query }) => {
            let indexer = WorkspaceIndexer::new(cwd);
            let symbols = match query {
                Some(query) => indexer.search(&query)?,
                None => indexer.index()?,
            };
            emit(
                cli.output_format,
                &serde_json::to_string_pretty(&symbols)?,
                serde_json::to_value(symbols)?,
            )?;
        }
        Some(Command::Remote { prompt }) => {
            let prompt = join_required_text("remote", prompt)?;
            let value = crate::entrypoints::remote::enqueue(prompt.clone()).await?;
            emit(
                cli.output_format,
                &serde_json::to_string_pretty(&value)?,
                json!({"command": "remote", "prompt": prompt, "job": value["job"].clone()}),
            )?;
        }
        None => run_tui(engine).await?,
    }

    Ok(())
}

fn apply_runtime_overrides(runtime: &mut runtime::AppRuntime, cli: &Cli) -> Result<()> {
    if let Some(model) = &cli.model {
        runtime.config.provider.model = model.clone();
    }

    runtime.config.permission_mode = if cli.dangerously_skip_permissions {
        PermissionMode::DangerFullAccess
    } else if let Some(mode) = &cli.permission_mode {
        parse_permission_mode(mode)?
    } else {
        runtime.config.permission_mode
    };

    Ok(())
}

fn emit(format: OutputFormat, text: &str, value: Value) -> Result<()> {
    match format {
        OutputFormat::Text => {
            println!("{text}");
        }
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&value)?);
        }
    }
    Ok(())
}

fn join_required_text(label: &str, chunks: Vec<String>) -> Result<String> {
    let joined = chunks.join(" ").trim().to_string();
    if joined.is_empty() {
        Err(anyhow!("{label} text is required"))
    } else {
        Ok(joined)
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

async fn login(runtime: &runtime::AppRuntime) -> Result<Value> {
    let source = if std::env::var("ANTHROPIC_API_KEY").is_ok() {
        "ANTHROPIC_API_KEY"
    } else if std::env::var("OPENAI_API_KEY").is_ok() {
        "OPENAI_API_KEY"
    } else if let Some(name) = &runtime.config.provider.api_key_env {
        if std::env::var(name).is_ok() {
            name.as_str()
        } else {
            ""
        }
    } else {
        ""
    };

    if source.is_empty() {
        return Err(anyhow!(
            "set ANTHROPIC_API_KEY, OPENAI_API_KEY, or the configured provider api_key_env before login"
        ));
    }

    let path = auth_path(runtime);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let payload = json!({
        "provider_kind": runtime.config.provider.kind,
        "model": runtime.config.provider.model,
        "source_env": source,
        "stored_at": Utc::now(),
    });
    tokio::fs::write(&path, serde_json::to_string_pretty(&payload)?).await?;
    Ok(json!({"path": path, "login": payload}))
}

async fn logout(runtime: &runtime::AppRuntime) -> Result<Value> {
    let path = auth_path(runtime);
    let existed = path.exists();
    if existed {
        tokio::fs::remove_file(&path).await?;
    }
    Ok(json!({"path": path, "removed": existed}))
}

async fn init_workspace(runtime: &runtime::AppRuntime) -> Result<Value> {
    runtime.persist_config().await?;
    let path = runtime::AppConfig::config_path(&runtime.config.cwd);
    Ok(json!({
        "config_path": path,
        "provider_kind": runtime.config.provider.kind,
        "model": runtime.config.provider.model,
        "permission_mode": runtime.config.permission_mode.as_str(),
    }))
}

fn doctor_report(runtime: &runtime::AppRuntime, allowed_tools: Option<&str>) -> Value {
    let config_path = runtime::AppConfig::config_path(&runtime.config.cwd);
    let auth_path = auth_path(runtime);
    json!({
        "cwd": runtime.config.cwd,
        "config_path": config_path,
        "config_exists": config_path.exists(),
        "data_dir": runtime.config.data_dir,
        "session_id": runtime.session.id,
        "provider_kind": runtime.config.provider.kind,
        "model": runtime.config.provider.model,
        "permission_mode": runtime.config.permission_mode.as_str(),
        "auth_path": auth_path,
        "auth_exists": auth_path.exists(),
        "slash_commands": crate::commands::public_names(),
        "cli_commands": public_cli_commands(),
        "tool_count": crate::tools::public_names().len(),
        "allowed_tools": allowed_tools,
    })
}

async fn self_update(cwd: &PathBuf) -> Result<Value> {
    let output = TokioCommand::new("cargo")
        .args(["build", "--release", "--bin", "claw"])
        .current_dir(cwd)
        .output()
        .await
        .context("failed to rebuild release binary")?;
    if !output.status.success() {
        return Err(anyhow!(
            "cargo build --release --bin claw failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(json!({
        "rebuilt": true,
        "binary": cwd.join("target/release/claw"),
        "stdout": String::from_utf8_lossy(&output.stdout).trim(),
    }))
}

fn auth_path(runtime: &runtime::AppRuntime) -> PathBuf {
    runtime.config.data_dir.join("auth.json")
}

struct UiState {
    log: Vec<String>,
    input: String,
}

async fn run_tui(mut engine: QueryEngine) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut ui = UiState {
        log: vec!["clawcode ready".to_string()],
        input: String::new(),
    };

    let result = loop {
        terminal.draw(|frame| render(frame, &ui))?;
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        if let Event::Key(key) = event::read()? {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                break Ok(());
            }
            match key.code {
                KeyCode::Char(ch) => ui.input.push(ch),
                KeyCode::Backspace => {
                    ui.input.pop();
                }
                KeyCode::Enter => {
                    let input = std::mem::take(&mut ui.input);
                    if input.trim().is_empty() {
                        continue;
                    }
                    ui.log.push(format!("> {input}"));
                    let response = if input.starts_with('/') {
                        commands::dispatch(&mut engine, &input).await?
                    } else {
                        commands::CommandResult {
                            output: crate::entrypoints::repl::prompt(&mut engine, &input).await?,
                            should_exit: false,
                        }
                    };
                    if !response.output.is_empty() {
                        ui.log.push(response.output);
                    }
                    if response.should_exit {
                        break Ok(());
                    }
                }
                KeyCode::Esc => break Ok(()),
                _ => {}
            }
        }
    };

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

fn render(frame: &mut ratatui::Frame, ui: &UiState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(3)])
        .split(frame.area());

    let body = Paragraph::new(ui.log.join("\n"))
        .block(Block::default().title("clawcode").borders(Borders::ALL))
        .wrap(Wrap { trim: false });
    frame.render_widget(body, chunks[0]);

    let input = Paragraph::new(ui.input.as_str())
        .block(Block::default().title("input").borders(Borders::ALL));
    frame.render_widget(input, chunks[1]);
    frame.set_cursor_position((chunks[1].x + ui.input.len() as u16 + 1, chunks[1].y + 1));
}
