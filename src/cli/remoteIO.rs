use anyhow::Result;

pub async fn list_queue() -> Result<Vec<::remote::RemoteJob>> {
    ::remote::RemoteQueue::default().list().await
}
