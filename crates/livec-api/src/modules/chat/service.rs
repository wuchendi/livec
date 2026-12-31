//! Delivery of the chat to connected clients.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::broadcast::{Receiver, Sender};
use uuid::Uuid;

use super::Message;

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ChatEvent {
    /// Replaces everything the client has.
    History {
        messages: Vec<Message>,
    },
    Message {
        message: Message,
    },
    Delete {
        id: i64,
    },
}

impl ChatEvent {
    pub fn to_json(&self) -> Arc<str> {
        serde_json::to_string(self).unwrap_or_default().into()
    }
}

/// Passes events of all chats to the connections of this process.
pub struct Chat(Sender<(Uuid, Arc<str>)>);

impl Default for Chat {
    fn default() -> Self {
        Self(Sender::new(1024))
    }
}

impl Chat {
    pub fn send(&self, chat: Uuid, event: &ChatEvent) {
        // Fails only when nobody is connected
        let _ = self.0.send((chat, event.to_json()));
    }

    pub fn subscribe(&self) -> Receiver<(Uuid, Arc<str>)> {
        self.0.subscribe()
    }
}
