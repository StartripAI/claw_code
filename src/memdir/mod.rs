use std::path::PathBuf;

use crate::query_engine::QueryEngine;

pub fn path(engine: &QueryEngine) -> PathBuf {
    engine.runtime().config.data_dir.join("memdir")
}
