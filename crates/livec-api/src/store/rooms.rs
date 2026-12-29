//! Rooms and their latest broadcast.

use serde::{Deserialize, Serialize};
use serde_json::{Map, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::{EndReason, Result, Status, Store, Subject, record_by};
use crate::{accounts::User, credential::hash};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Mode {
    /// One publisher.
    Standard,
    /// A stage for the streamer and guests.
    Cohost,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Room {
    pub id: Uuid,
    pub name: String,
    pub mode: Mode,
    pub description: String,
    pub chat_pause_seconds: i32,
    pub owner_id: Option<Uuid>,
    /// Username of the owner.
    pub owner: Option<String>,
    /// The latest broadcast, like the fields below.
    pub broadcast_id: Option<Uuid>,
    pub status: Option<Status>,
    pub end_reason: Option<EndReason>,
    /// When it first went live.
    pub live_ms: Option<i64>,
}

impl Room {
    /// The latest broadcast has not ended.
    pub fn is_active(&self) -> bool {
        self.status.is_some_and(|status| status != Status::Ended)
    }

    /// The active co-host broadcast.
    pub fn stage(&self) -> Option<Uuid> {
        self.broadcast_id.filter(|_| self.mode == Mode::Cohost && self.is_active())
    }
}

/// New values; missing ones stay as they are.
#[derive(Clone, Copy, Default)]
pub struct RoomEdit<'a> {
    pub name: Option<&'a str>,
    pub mode: Option<Mode>,
    pub description: Option<&'a str>,
    pub chat_pause_seconds: Option<i32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Changed {
    Yes,
    /// The room has an active broadcast.
    Busy,
    NotFound,
}

impl Store {
    pub(super) async fn load_rooms(&self) -> Result<Vec<Room>> {
        sqlx::query_as(
            "SELECT r.id, r.name, r.mode, r.description, r.chat_pause_seconds, r.owner_id, u.username AS owner,
                 b.id AS broadcast_id, b.status, b.end_reason,
                 (extract(epoch FROM b.live_at) * 1000)::bigint AS live_ms
             FROM rooms r LEFT JOIN users u ON u.id = r.owner_id
             LEFT JOIN LATERAL (SELECT * FROM broadcasts WHERE room_id = r.id ORDER BY created_at DESC LIMIT 1) b ON true
             WHERE r.deleted_at IS NULL
             ORDER BY (b.status = 'live') DESC NULLS LAST, (b.status <> 'ended') DESC NULLS LAST, r.created_at DESC",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Lists up to `limit` rooms that fit, live rooms first, then other active ones.
    pub fn rooms(&self, limit: usize, fits: impl Fn(&Room) -> bool) -> Vec<Room> {
        self.memory().iter().filter(|room| fits(room)).take(limit).cloned().collect()
    }

    pub fn room(&self, id: Uuid) -> Option<Room> {
        self.memory().iter().find(|room| room.id == id).cloned()
    }

    pub async fn create_room(&self, owner: Uuid, name: &str, mode: Mode, description: &str, by: Option<&User>) -> Result<Uuid> {
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO rooms (id, name, mode, owner_id, description) VALUES ($1, $2, $3, $4, $5)")
            .bind(id)
            .bind(name)
            .bind(mode)
            .bind(owner)
            .bind(description)
            .execute(&mut *tx)
            .await?;
        record_by(&mut tx, by, "room.create", Subject::room(id).with(json!({ "name": name, "mode": mode }))).await?;
        tx.commit().await?;
        self.after_change().await;
        Ok(id)
    }

    /// The mode cannot change during a broadcast.
    pub async fn update_room(&self, room: Uuid, edit: RoomEdit<'_>, by: Option<&User>) -> Result<Changed> {
        let mut tx = self.pool.begin().await?;
        let Some(old) = lock_room(&mut tx, room).await? else { return Ok(Changed::NotFound) };
        if edit.mode.is_some_and(|m| m != old.mode) && has_broadcast(&mut tx, room).await? {
            return Ok(Changed::Busy);
        }
        sqlx::query(
            "UPDATE rooms SET name = coalesce($2, name), mode = coalesce($3, mode), description = coalesce($4, description),
                 chat_pause_seconds = coalesce($5, chat_pause_seconds)
             WHERE id = $1",
        )
        .bind(room)
        .bind(edit.name)
        .bind(edit.mode)
        .bind(edit.description)
        .bind(edit.chat_pause_seconds)
        .execute(&mut *tx)
        .await?;
        let fields = [
            ("name", json!(old.name), json!(edit.name)),
            ("mode", json!(old.mode), json!(edit.mode)),
            ("description", json!(old.description), json!(edit.description)),
            ("chat_pause_seconds", json!(old.chat_pause_seconds), json!(edit.chat_pause_seconds)),
        ];
        let changes: Map<_, _> = fields
            .into_iter()
            .filter(|(_, old, new)| !new.is_null() && new != old)
            .map(|(field, old, new)| (field.into(), json!([old, new])))
            .collect();
        if !changes.is_empty() {
            record_by(&mut tx, by, "room.update", Subject::room(room).with(json!({ "changes": changes }))).await?;
        }
        tx.commit().await?;
        self.after_change().await;
        Ok(Changed::Yes)
    }

    pub async fn delete_room(&self, room: Uuid, by: Option<&User>) -> Result<Changed> {
        let mut tx = self.pool.begin().await?;
        if lock_room(&mut tx, room).await?.is_none() {
            return Ok(Changed::NotFound);
        }
        if has_broadcast(&mut tx, room).await? {
            return Ok(Changed::Busy);
        }
        sqlx::query("UPDATE rooms SET deleted_at = now() WHERE id = $1").bind(room).execute(&mut *tx).await?;
        record_by(&mut tx, by, "room.delete", Subject::room(room)).await?;
        self.commit_replays(tx, &[room]).await?;
        self.after_change().await;
        Ok(Changed::Yes)
    }

    pub async fn set_stream_key(&self, room: Uuid, key: &str, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query("UPDATE rooms SET stream_key_hash = $2 WHERE id = $1 AND deleted_at IS NULL")
            .bind(room)
            .bind(hash(key))
            .execute(&mut *tx)
            .await?;
        let is_set = done.rows_affected() == 1;
        if is_set {
            record_by(&mut tx, by, "room.reset_key", Subject::room(room)).await?;
        }
        tx.commit().await?;
        Ok(is_set)
    }
}

/// What a `RoomEdit` changes.
#[derive(sqlx::FromRow)]
struct Settings {
    name: String,
    mode: Mode,
    description: String,
    chat_pause_seconds: i32,
}

/// Keeps broadcasts from starting until the transaction ends.
async fn lock_room(tx: &mut PgConnection, room: Uuid) -> Result<Option<Settings>> {
    sqlx::query_as(
        "SELECT name, mode, description, chat_pause_seconds FROM rooms WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(room)
    .fetch_optional(tx)
    .await
}

async fn has_broadcast(tx: &mut PgConnection, room: Uuid) -> Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM broadcasts WHERE room_id = $1 AND status <> 'ended')")
        .bind(room)
        .fetch_one(tx)
        .await
}
