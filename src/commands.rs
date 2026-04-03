use crate::query_engine::QueryEngine;
use anyhow::Result;

pub use ::commands::{CommandResult, CommandSpec};

pub fn catalog() -> Vec<CommandSpec> {
    ::commands::catalog()
}

pub fn public_names() -> Vec<String> {
    ::commands::public_names()
}

pub async fn dispatch(engine: &mut QueryEngine, input: &str) -> Result<CommandResult> {
    if let Some(canonical) = canonical_command_name(input)
        && let Some(result) = dispatch_root_owned(engine, &canonical, input).await?
    {
        return Ok(result);
    }
    ::commands::dispatch(engine.runtime_mut(), input).await
}

pub fn module_root() -> &'static str {
    "src/commands"
}

async fn dispatch_root_owned(
    engine: &mut QueryEngine,
    canonical: &str,
    input: &str,
) -> Result<Option<CommandResult>> {
    let output = match canonical {
        "/clear" => Some(crate::command_modules::clear::run(engine).await?),
        "/compact" => Some(crate::command_modules::compact::run(engine).await?),
        "/config" => Some(crate::command_modules::config::run(engine)?),
        "/doctor" => Some(crate::command_modules::doctor::run(engine)?),
        "/diff" => Some(crate::command_modules::diff::run(engine).await?),
        "/export" => Some(crate::command_modules::export::run(engine, input).await?),
        "/model" => Some(crate::command_modules::model::run(engine, input).await?),
        "/status" => Some(crate::command_modules::status::run(engine)?),
        "/permissions" => Some(crate::command_modules::permissions::run(engine, input).await?),
        "/version" => Some(crate::command_modules::version::run(engine)?),
        "/session" => Some(crate::command_modules::resume::run(engine, input).await?),
        "/mcp" => Some(crate::command_modules::mcp::run(engine).await?),
        "/tasks" => Some(crate::command_modules::tasks::run(engine)?),
        "/plan" => Some(crate::command_modules::plan::run(engine, input)?),
        "/worktree" => Some(crate::command_modules::worktree::run(engine, input)?),
        "/plugin" => Some(crate::command_modules::plugin::run(engine)?),
        "/bridge" => Some(crate::command_modules::bridge::run().await?),
        "/voice" => Some(crate::command_modules::voice::run()?),
        "/vim" => Some(crate::command_modules::vim::run()?),
        "/theme" => Some(crate::command_modules::theme::run()?),
        "/output-style" => Some(crate::command_modules::output_style::run()?),
        "/context" => Some(crate::command_modules::context::run(engine)?),
        "/skills" => Some(crate::command_modules::skills::run()?),
        "/memory" => Some(crate::command_modules::memory::run(engine, input).await?),
        "/cost" => Some(crate::command_modules::cost::run(engine)?),
        _ => None,
    };

    Ok(output.map(|output| CommandResult {
        output,
        should_exit: canonical == "/exit" || input.trim() == "exit",
    }))
}

fn canonical_command_name(input: &str) -> Option<String> {
    let token = input
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim()
        .trim_start_matches('/');
    if token.is_empty() {
        return None;
    }
    for spec in catalog() {
        if spec.name.trim_start_matches('/') == token
            || spec
                .aliases
                .iter()
                .any(|alias| alias.trim_start_matches('/') == token)
        {
            return Some(spec.name.to_string());
        }
    }
    None
}
