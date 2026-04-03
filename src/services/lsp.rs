use anyhow::Result;
use serde_json::{Value, to_value};

pub fn status(cwd: std::path::PathBuf) -> Result<Value> {
    let indexer = lsp::WorkspaceIndexer::new(cwd);
    Ok(to_value(indexer.index()?)?)
}
