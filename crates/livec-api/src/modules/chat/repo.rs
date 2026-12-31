//! Chat messages and mutes.

use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use super::ChatEvent;
use crate::{
    modules::{
        account::User,
        audit::{Subject, record_by},
    },
    store::{Result, Store},
};

/// Messages that a client gets when it connects.
const HISTORY: i64 = 200;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Message {
    pub id: i64,
    /// `message`, or `live` and `ended` for the marks of a broadcast.
    pub kind: String,
    /// Missing once the user is deleted.
    pub user_id: Option<Uuid>,
    pub username: String,
    pub text: String,
    pub at_ms: i64,
}

pub enum Posted {
    Yes(Message),
    Muted,
    /// The room is gone, or the user is not in the session any more.
    Closed,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct MutedUser {
    pub id: Uuid,
    pub username: String,
}

impl Store {
    /// Adds a message to the chat of a room, whether or not it is live, or of a session in which the user is present.
    pub async fn post_message(&self, chat: Uuid, user: &User, text: &str) -> Result<Posted> {
        let message = sqlx::query_as(
            "INSERT INTO messages (chat_id, user_id, username, text)
             SELECT $1, $2, $3, $4 WHERE (EXISTS (SELECT 1 FROM rooms WHERE id = $1 AND deleted_at IS NULL)
                 OR EXISTS (SELECT 1 FROM meeting_stays WHERE session_id = $1 AND user_id = $2 AND status = 'present'))
             AND NOT EXISTS (SELECT 1 FROM mutes WHERE chat_id = $1 AND user_id = $2)
             RETURNING id, kind, user_id, username, text, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms",
        )
        .bind(chat)
        .bind(user.id)
        .bind(&user.username)
        .bind(text)
        .fetch_optional(&self.pool)
        .await?;
        if let Some(message) = message {
            return Ok(Posted::Yes(message));
        }
        let is_muted = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mutes WHERE chat_id = $1 AND user_id = $2)");
        Ok(if is_muted.bind(chat).bind(user.id).fetch_one(&self.pool).await? { Posted::Muted } else { Posted::Closed })
    }

    /// Marks in the chat of a room that a broadcast went `live` or `ended`. That already happened, so a failure is only logged.
    pub(crate) async fn mark_chat(&self, chat: Uuid, kind: &str) {
        let mark = sqlx::query_as(
            "INSERT INTO messages (chat_id, kind) VALUES ($1, $2)
             RETURNING id, kind, user_id, username, text, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms",
        );
        match mark.bind(chat).bind(kind).fetch_one(&self.pool).await {
            Ok(message) => self.chat().send(chat, &ChatEvent::Message { message }),
            Err(error) => tracing::error!(%error, room = %chat, kind, "chat not marked"),
        }
    }

    /// The last messages of the chat, oldest first.
    pub async fn messages(&self, chat: Uuid) -> Result<Vec<Message>> {
        let mut messages: Vec<Message> = sqlx::query_as(
            "SELECT id, kind, user_id, username, text, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms FROM messages
             WHERE chat_id = $1 ORDER BY id DESC LIMIT $2",
        )
        .bind(chat)
        .bind(HISTORY)
        .fetch_all(&self.pool)
        .await?;
        messages.reverse();
        Ok(messages)
    }

    /// Deletes a message of the chat, or only of `author` when given.
    pub async fn delete_message(&self, chat: Uuid, id: i64, author: Option<Uuid>, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let deleted: Option<(String, String)> = sqlx::query_as(
            "DELETE FROM messages WHERE id = $2 AND chat_id = $1 AND kind = 'message' AND ($3 IS NULL OR user_id = $3)
             RETURNING username, text",
        )
        .bind(chat)
        .bind(id)
        .bind(author)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((username, text)) = &deleted {
            let detail = json!({ "user": username, "text": text });
            record_by(&mut tx, by, "chat.delete_message", Subject::chat(chat).with(detail)).await?;
        }
        tx.commit().await?;
        Ok(deleted.is_some())
    }

    pub async fn delete_old_messages(&self, keep_days: u16) -> Result<()> {
        sqlx::query("DELETE FROM messages WHERE created_at < now() - make_interval(days => $1)")
            .bind(i32::from(keep_days))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Stops a user from writing in the chat. Returns false when there is no such user.
    pub async fn mute_user(&self, chat: Uuid, user: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let username: Option<String> = sqlx::query_scalar(
            "WITH target AS (SELECT id, username FROM users WHERE id = $2 AND EXISTS (SELECT 1 FROM chats WHERE id = $1)),
             added AS (INSERT INTO mutes (chat_id, user_id) SELECT $1, id FROM target ON CONFLICT DO NOTHING)
             SELECT username FROM target",
        )
        .bind(chat)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(username) = &username {
            record_by(&mut tx, by, "chat.mute", Subject::chat(chat).with(json!({ "user": username }))).await?;
        }
        tx.commit().await?;
        Ok(username.is_some())
    }

    /// Lets a muted user write again. Returns false when the user is not muted.
    pub async fn unmute_user(&self, chat: Uuid, user: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let username: Option<String> = sqlx::query_scalar(
            "DELETE FROM mutes m USING users u WHERE m.chat_id = $1 AND m.user_id = $2 AND u.id = m.user_id
             RETURNING u.username",
        )
        .bind(chat)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(username) = &username {
            record_by(&mut tx, by, "chat.unmute", Subject::chat(chat).with(json!({ "user": username }))).await?;
        }
        tx.commit().await?;
        Ok(username.is_some())
    }

    pub async fn muted_users(&self, chat: Uuid) -> Result<Vec<MutedUser>> {
        sqlx::query_as(
            "SELECT u.id, u.username FROM mutes m JOIN users u ON u.id = m.user_id WHERE m.chat_id = $1 ORDER BY m.created_at",
        )
        .bind(chat)
        .fetch_all(&self.pool)
        .await
    }
}
