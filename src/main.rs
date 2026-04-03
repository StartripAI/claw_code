use anyhow::Result;
use clawcode::{
    commands as command_registry, entrypoints, query_engine, screens, setup, tools as tool_registry,
};

#[tokio::main]
async fn main() -> Result<()> {
    let cwd = std::env::current_dir()?;
    let _prefetch = entrypoints::init::run(&cwd).await?;
    let _ = command_registry::public_names();
    let _ = tool_registry::public_names();
    let _ = screens::screen_names();
    let _ = query_engine::module_marker();
    let _ = setup::feature_flags();
    entrypoints::cli::run_from_env().await
}
