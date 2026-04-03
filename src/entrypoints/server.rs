use anyhow::Result;
use std::sync::Arc;
use tokio::sync::Mutex;

pub async fn serve(addr: &str, runtime: runtime::AppRuntime) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let runtime = Arc::new(Mutex::new(runtime));
    ::server::serve(runtime, listener).await
}
