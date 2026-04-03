use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeEvent {
    pub id: String,
    pub kind: String,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Clone)]
pub struct InProcessBridge {
    sender: mpsc::Sender<BridgeEvent>,
}

pub struct BridgeInbox {
    receiver: mpsc::Receiver<BridgeEvent>,
}

impl InProcessBridge {
    pub fn new(buffer: usize) -> (Self, BridgeInbox) {
        let (sender, receiver) = mpsc::channel(buffer);
        (Self { sender }, BridgeInbox { receiver })
    }

    pub async fn publish(&self, kind: impl Into<String>, payload: Value) -> Result<()> {
        self.sender
            .send(BridgeEvent {
                id: Uuid::new_v4().to_string(),
                kind: kind.into(),
                created_at: Utc::now(),
                payload,
            })
            .await
            .context("bridge receiver dropped")
    }
}

impl BridgeInbox {
    pub async fn next(&mut self) -> Option<BridgeEvent> {
        self.receiver.recv().await
    }
}
