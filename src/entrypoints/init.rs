use anyhow::Result;
use serde_json::Value;
use std::path::Path;

pub async fn run(cwd: &Path) -> Result<Value> {
    crate::setup::startup_prefetch(cwd).await
}
