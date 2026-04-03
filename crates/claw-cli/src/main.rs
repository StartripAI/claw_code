use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    claw_cli::run_from_env().await
}
