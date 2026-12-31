//! Rooms and their latest broadcast.

use serde::{Deserialize, Serialize};
use serde_json::{Map, json};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::Access;
use crate::{
    modules::{
        account::User,
        audit::{Subject, record_by},
        broadcast::{EndReason, Status},
        stage::take_seats,
    },
    store::{Result, Store},
};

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
    pub access: Access,
    /// Only with `Access::Password`.
    pub password_hash: Option<String>,
    /// Users who may enter while the room is private, without banned ones.
    pub invited: Vec<Uuid>,
    pub description: String,
    pub chat_pause_seconds: i32,
    /// When the next broadcast is announced for. Others see it through `Room::announcement`.
    pub announced_ms: Option<i64>,
    pub announcement: String,
    /// The reminder was sent or is not needed.
    pub is_reminded: bool,
    /// Version of its own cover.
    pub cover: Option<Uuid>,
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
    pub access: Option<Access>,
    pub password_hash: Option<&'a str>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Invited {
    pub id: Uuid,
    pub username: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Changed {
    Yes,
    /// The room has an active broadcast.
    Busy,
    /// A password is missing, or given for another access.
    NoPassword,
    NotFound,
}

/// Reads the given rooms, or all.
pub(crate) async fn load_rooms(db: impl PgExecutor<'_>, only: Option<&[Uuid]>) -> Result<Vec<Room>> {
    sqlx::query_as(
        "SELECT r.id, r.name, r.mode, r.access, r.password_hash, r.description, r.chat_pause_seconds, r.owner_id,
             (extract(epoch FROM r.announced_for) * 1000)::bigint AS announced_ms, r.announcement, r.is_reminded,
             (SELECT c.version FROM room_covers c WHERE c.room_id = r.id) AS cover,
             ARRAY (SELECT i.user_id FROM room_invitations i JOIN users g ON g.id = i.user_id
                 WHERE i.room_id = r.id AND g.banned_at IS NULL ORDER BY i.user_id) AS invited,
             u.username AS owner, b.id AS broadcast_id, b.status, b.end_reason,
             (extract(epoch FROM b.live_at) * 1000)::bigint AS live_ms
         FROM rooms r LEFT JOIN users u ON u.id = r.owner_id
         LEFT JOIN LATERAL (SELECT * FROM broadcasts WHERE room_id = r.id ORDER BY created_at DESC LIMIT 1) b ON true
         WHERE r.deleted_at IS NULL AND ($1 IS NULL OR r.id = ANY ($1))
         ORDER BY (b.status = 'live') DESC NULLS LAST, (b.status <> 'ended') DESC NULLS LAST, r.created_at DESC",
    )
    .bind(only)
    .fetch_all(db)
    .await
}

impl Store {
    /// Lists up to `limit` rooms that fit, live rooms first, then other active ones.
    pub fn rooms(&self, limit: usize, fits: impl Fn(&Room) -> bool) -> Vec<Room> {
        self.memory().iter().filter(|room| fits(room)).take(limit).cloned().collect()
    }

    pub fn room(&self, id: Uuid) -> Option<Room> {
        self.memory().iter().find(|room| room.id == id).cloned()
    }

    /// Adds an open room.
    pub async fn create_room(&self, owner: Uuid, name: &str, mode: Mode, description: &str, by: Option<&User>) -> Result<Uuid> {
        self.create_room_with_access(owner, name, mode, description, (Access::Open, None), by).await
    }

    /// A password hash belongs to `Access::Password` and to nothing else.
    pub async fn create_room_with_access(
        &self,
        owner: Uuid,
        name: &str,
        mode: Mode,
        description: &str,
        (access, password_hash): (Access, Option<&str>),
        by: Option<&User>,
    ) -> Result<Uuid> {
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        let sql = "WITH chat AS (INSERT INTO chats (id) VALUES ($1))
             INSERT INTO rooms (id, name, mode, owner_id, description, access, password_hash)
             VALUES ($1, $2, $3, $4, $5, $6, $7)";
        sqlx::query(sql)
            .bind(id)
            .bind(name)
            .bind(mode)
            .bind(owner)
            .bind(description)
            .bind(access)
            .bind(password_hash)
            .execute(&mut *tx)
            .await?;
        let mut detail = json!({ "name": name, "mode": mode });
        if access != Access::Open {
            detail["access"] = json!(access);
        }
        record_by(&mut tx, by, "room.create", Subject::room(id).with(detail)).await?;
        tx.commit().await?;
        self.after_change().await;
        Ok(id)
    }

    /// The mode cannot change during a broadcast. Changed access takes the seats of those who may no longer enter.
    pub async fn update_room(&self, room: Uuid, edit: RoomEdit<'_>, by: Option<&User>) -> Result<Changed> {
        let mut tx = self.pool.begin().await?;
        let Some(old) = lock_room(&mut tx, room).await? else { return Ok(Changed::NotFound) };
        if edit.mode.is_some_and(|m| m != old.mode) && has_broadcast(&mut tx, room).await? {
            return Ok(Changed::Busy);
        }
        let access = edit.access.unwrap_or(old.access);
        let is_password_reset = edit.password_hash.is_some();
        let kept = old.password_hash.as_deref().filter(|_| access == Access::Password);
        let password_hash = edit.password_hash.or(kept);
        if (access == Access::Password) != password_hash.is_some() {
            return Ok(Changed::NoPassword);
        }
        sqlx::query(
            "UPDATE rooms SET name = coalesce($2, name), mode = coalesce($3, mode), description = coalesce($4, description),
                 chat_pause_seconds = coalesce($5, chat_pause_seconds), access = $6, password_hash = $7
             WHERE id = $1",
        )
        .bind(room)
        .bind(edit.name)
        .bind(edit.mode)
        .bind(edit.description)
        .bind(edit.chat_pause_seconds)
        .bind(access)
        .bind(password_hash)
        .execute(&mut *tx)
        .await?;
        if access != old.access || is_password_reset {
            take_seats(&mut tx, Some(room), None).await?;
        }
        let fields = [
            ("name", json!(old.name), json!(edit.name)),
            ("mode", json!(old.mode), json!(edit.mode)),
            ("description", json!(old.description), json!(edit.description)),
            ("chat_pause_seconds", json!(old.chat_pause_seconds), json!(edit.chat_pause_seconds)),
            ("access", json!(old.access), json!(edit.access)),
        ];
        let changes: Map<_, _> = fields
            .into_iter()
            .filter(|(_, old, new)| !new.is_null() && new != old)
            .map(|(field, old, new)| (field.into(), json!([old, new])))
            .collect();
        if !changes.is_empty() || is_password_reset {
            let mut detail = json!({ "changes": changes });
            if is_password_reset {
                detail["is_password_reset"] = json!(true);
            }
            record_by(&mut tx, by, "room.update", Subject::room(room).with(detail)).await?;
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
        sqlx::query("DELETE FROM room_covers WHERE room_id = $1").bind(room).execute(&mut *tx).await?;
        record_by(&mut tx, by, "room.delete", Subject::room(room)).await?;
        self.commit_replays(tx, &[room]).await?;
        self.after_change().await;
        Ok(Changed::Yes)
    }

    pub async fn invited_users(&self, room: Uuid) -> Result<Vec<Invited>> {
        sqlx::query_as(
            "SELECT u.id, u.username FROM room_invitations i JOIN users u ON u.id = i.user_id
             WHERE i.room_id = $1 ORDER BY i.created_at, u.id",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await
    }

    /// Returns false when there is no such user. Inviting again changes nothing.
    pub async fn invite(&self, room: Uuid, username: &str, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let user: Option<(Uuid, String)> =
            sqlx::query_as("SELECT id, username FROM users WHERE username = lower($1) AND role <> 'guest' FOR KEY SHARE")
                .bind(username)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((id, username)) = user else { return Ok(false) };
        let added = sqlx::query("INSERT INTO room_invitations (room_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING");
        if added.bind(room).bind(id).execute(&mut *tx).await?.rows_affected() == 1 {
            record_by(&mut tx, by, "room.invite", Subject::room(room).with(json!({ "user": username }))).await?;
        }
        tx.commit().await?;
        self.after_change().await;
        Ok(true)
    }

    /// Takes an invitation back, and with it the seat in a private room. Returns false when the user was not invited.
    pub async fn uninvite(&self, room: Uuid, user: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let Some(settings) = lock_room(&mut tx, room).await? else { return Ok(false) };
        let username: Option<String> = sqlx::query_scalar(
            "DELETE FROM room_invitations i USING users u WHERE i.room_id = $1 AND i.user_id = $2 AND u.id = i.user_id
             RETURNING u.username",
        )
        .bind(room)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(username) = username else { return Ok(false) };
        // The list counts only for private rooms
        if settings.access == Access::Private {
            take_seats(&mut tx, Some(room), Some(user)).await?;
        }
        record_by(&mut tx, by, "room.uninvite", Subject::room(room).with(json!({ "user": username }))).await?;
        tx.commit().await?;
        self.after_change().await;
        Ok(true)
    }
}

/// What a `RoomEdit` changes.
#[derive(sqlx::FromRow)]
struct Settings {
    name: String,
    mode: Mode,
    description: String,
    chat_pause_seconds: i32,
    access: Access,
    password_hash: Option<String>,
}

/// Keeps broadcasts from starting until the transaction ends.
async fn lock_room(tx: &mut PgConnection, room: Uuid) -> Result<Option<Settings>> {
    sqlx::query_as(
        "SELECT name, mode, description, chat_pause_seconds, access, password_hash FROM rooms WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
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
