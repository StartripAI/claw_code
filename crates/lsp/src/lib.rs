use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSymbol {
    pub kind: String,
    pub name: String,
    pub path: PathBuf,
    pub line: usize,
}

#[derive(Clone)]
pub struct WorkspaceIndexer {
    root: PathBuf,
}

impl WorkspaceIndexer {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn index(&self) -> Result<Vec<WorkspaceSymbol>> {
        let patterns = vec![
            ("rust_fn", Regex::new(r"^\s*fn\s+([A-Za-z0-9_]+)")?),
            ("rust_struct", Regex::new(r"^\s*struct\s+([A-Za-z0-9_]+)")?),
            ("python_def", Regex::new(r"^\s*def\s+([A-Za-z0-9_]+)")?),
            (
                "ts_fn",
                Regex::new(r"^\s*(?:export\s+)?(?:async\s+)?function\s+([A-Za-z0-9_]+)")?,
            ),
            (
                "class",
                Regex::new(r"^\s*(?:export\s+)?class\s+([A-Za-z0-9_]+)")?,
            ),
        ];

        let mut symbols = Vec::new();
        for entry in WalkDir::new(&self.root)
            .into_iter()
            .flatten()
            .filter(|entry| entry.file_type().is_file())
        {
            if !is_indexed_file(entry.path()) {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(entry.path()) {
                for (line_number, line) in content.lines().enumerate() {
                    for (kind, pattern) in &patterns {
                        if let Some(capture) = pattern.captures(line) {
                            symbols.push(WorkspaceSymbol {
                                kind: (*kind).to_string(),
                                name: capture[1].to_string(),
                                path: entry.path().to_path_buf(),
                                line: line_number + 1,
                            });
                        }
                    }
                }
            }
        }
        Ok(symbols)
    }

    pub fn search(&self, query: &str) -> Result<Vec<WorkspaceSymbol>> {
        Ok(self
            .index()?
            .into_iter()
            .filter(|symbol| symbol.name.contains(query))
            .collect())
    }
}

fn is_indexed_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default(),
        "rs" | "py" | "ts" | "tsx" | "js" | "jsx"
    )
}
