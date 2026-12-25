//! Chat messages, mutes, and their delivery to connected clients.

use std::sync::Arc;

use serde::Serialize;
use tokio::sync::broadcast::{Receiver, Sender};
use uuid::Uuid;

use crate::{accounts::User, store::Store};

type Result<T> = std::result::Result<T, sqlx::Error>;

/// Messages that a client gets when it connects.
const HISTORY: i64 = 200;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Message {
    pub id: i64,
    /// Missing once the user is deleted.
    pub user_id: Option<Uuid>,
    pub username: String,
    pub text: String,
    pub at_ms: i64,
}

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

/// Passes events of all rooms to the connections of this process.
pub struct Chat(Sender<(Uuid, Arc<str>)>);

impl Default for Chat {
    fn default() -> Self {
        Self(Sender::new(1024))
    }
}

impl Chat {
    pub fn send(&self, room: Uuid, event: &ChatEvent) {
        // Fails only when nobody is connected
        let _ = self.0.send((room, event.to_json()));
    }

    pub fn subscribe(&self) -> Receiver<(Uuid, Arc<str>)> {
        self.0.subscribe()
    }
}

pub enum Posted {
    Yes(Message),
    Muted,
    NoBroadcast,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct MutedUser {
    pub id: Uuid,
    pub username: String,
}

impl Store {
    /// Adds a message to the active broadcast of the room.
    pub async fn post_message(&self, room: Uuid, user: &User, text: &str) -> Result<Posted> {
        let message = sqlx::query_as(
            "INSERT INTO messages (broadcast_id, user_id, username, text)
             SELECT b.id, $2, $3, $4 FROM broadcasts b WHERE b.room_id = $1 AND b.status <> 'ended'
             AND NOT EXISTS (SELECT 1 FROM mutes WHERE room_id = $1 AND user_id = $2)
             RETURNING id, user_id, username, text, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms",
        )
        .bind(room)
        .bind(user.id)
        .bind(&user.username)
        .bind(text)
        .fetch_optional(&self.pool)
        .await?;
        if let Some(message) = message {
            return Ok(Posted::Yes(message));
        }
        let is_muted = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mutes WHERE room_id = $1 AND user_id = $2)");
        Ok(if is_muted.bind(room).bind(user.id).fetch_one(&self.pool).await? { Posted::Muted } else { Posted::NoBroadcast })
    }

    /// The last messages of the latest broadcast, oldest first.
    pub async fn messages(&self, room: Uuid) -> Result<Vec<Message>> {
        let mut messages: Vec<Message> = sqlx::query_as(
            "SELECT id, user_id, username, text, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms FROM messages
             WHERE broadcast_id = (SELECT id FROM broadcasts WHERE room_id = $1 ORDER BY created_at DESC LIMIT 1)
             ORDER BY id DESC LIMIT $2",
        )
        .bind(room)
        .bind(HISTORY)
        .fetch_all(&self.pool)
        .await?;
        messages.reverse();
        Ok(messages)
    }

    /// Deletes a message of the room and tells its author and text.
    pub async fn delete_message(&self, room: Uuid, id: i64) -> Result<Option<(String, String)>> {
        sqlx::query_as(
            "DELETE FROM messages m USING broadcasts b
             WHERE m.id = $2 AND b.id = m.broadcast_id AND b.room_id = $1 RETURNING m.username, m.text",
        )
        .bind(room)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn delete_old_messages(&self, keep_days: u16) -> Result<()> {
        sqlx::query("DELETE FROM messages WHERE created_at < now() - make_interval(days => $1)")
            .bind(i32::from(keep_days))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Stops a user from writing in the room and tells the username.
    pub async fn mute_user(&self, room: Uuid, user: Uuid) -> Result<Option<String>> {
        sqlx::query_scalar(
            "WITH target AS (SELECT id, username FROM users WHERE id = $2 AND EXISTS (SELECT 1 FROM rooms WHERE id = $1)),
             added AS (INSERT INTO mutes (room_id, user_id) SELECT $1, id FROM target ON CONFLICT DO NOTHING)
             SELECT username FROM target",
        )
        .bind(room)
        .bind(user)
        .fetch_optional(&self.pool)
        .await
    }

    /// Lets a muted user write again and tells the username.
    pub async fn unmute_user(&self, room: Uuid, user: Uuid) -> Result<Option<String>> {
        sqlx::query_scalar(
            "DELETE FROM mutes m USING users u WHERE m.room_id = $1 AND m.user_id = $2 AND u.id = m.user_id
             RETURNING u.username",
        )
        .bind(room)
        .bind(user)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn muted_users(&self, room: Uuid) -> Result<Vec<MutedUser>> {
        sqlx::query_as(
            "SELECT u.id, u.username FROM mutes m JOIN users u ON u.id = m.user_id WHERE m.room_id = $1 ORDER BY m.created_at",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await
    }
}
