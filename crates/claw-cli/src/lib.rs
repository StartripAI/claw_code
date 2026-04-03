use anyhow::Result;

pub async fn run_from_env() -> Result<()> {
    clawcode::entrypoints::cli::run_from_env().await
}

pub fn public_cli_commands() -> Vec<String> {
    clawcode::entrypoints::cli::public_cli_commands()
}
