use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::query_engine::QueryEngine;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeContextSnapshot {
    pub cwd: PathBuf,
    pub session_id: String,
    pub model: String,
    pub permission_mode: String,
}

pub fn gather(engine: &QueryEngine) -> RuntimeContextSnapshot {
    let runtime = engine.runtime();
    RuntimeContextSnapshot {
        cwd: runtime.config.cwd.clone(),
        session_id: runtime.session.id.clone(),
        model: runtime.config.provider.model.clone(),
        permission_mode: runtime.config.permission_mode.as_str().to_string(),
    }
}
