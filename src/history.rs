use anyhow::Result;
use runtime::SessionSummary;

use crate::query_engine::QueryEngine;

pub async fn list(engine: &QueryEngine) -> Result<Vec<SessionSummary>> {
    engine.list_sessions().await
}
