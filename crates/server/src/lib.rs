use anyhow::Result;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use runtime::AppRuntime;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;

pub type RuntimeHandle = Arc<Mutex<AppRuntime>>;

#[derive(Debug, Deserialize)]
pub struct PromptRequest {
    pub prompt: String,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub ok: bool,
}

pub fn router(runtime: RuntimeHandle) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/prompt", post(prompt))
        .route("/sessions", get(sessions))
        .with_state(runtime)
}

pub async fn serve(runtime: RuntimeHandle, listener: tokio::net::TcpListener) -> Result<()> {
    axum::serve(listener, router(runtime)).await?;
    Ok(())
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { ok: true })
}

async fn prompt(
    State(runtime): State<RuntimeHandle>,
    Json(request): Json<PromptRequest>,
) -> Result<Json<serde_json::Value>, ServerError> {
    let mut runtime = runtime.lock().await;
    let turn = runtime.send_user_prompt(&request.prompt).await?;
    Ok(Json(
        serde_json::to_value(turn).map_err(anyhow::Error::from)?,
    ))
}

async fn sessions(
    State(runtime): State<RuntimeHandle>,
) -> Result<Json<serde_json::Value>, ServerError> {
    let runtime = runtime.lock().await;
    let sessions = runtime.list_sessions().await?;
    Ok(Json(
        serde_json::to_value(sessions).map_err(anyhow::Error::from)?,
    ))
}

pub struct ServerError(anyhow::Error);

impl From<anyhow::Error> for ServerError {
    fn from(value: anyhow::Error) -> Self {
        Self(value)
    }
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        (StatusCode::INTERNAL_SERVER_ERROR, self.0.to_string()).into_response()
    }
}
