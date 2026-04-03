use anyhow::Result;
use serde_json::{Value, json};

pub async fn enqueue(prompt: String) -> Result<Value> {
    let job = ::remote::RemoteQueue::default().enqueue(prompt).await?;
    Ok(json!({ "job": job }))
}
