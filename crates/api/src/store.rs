//! Database access. Every state change is one conditional statement, so late or repeated events change nothing.

use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::credential::hash;

type Result<T> = std::result::Result<T, sqlx::Error>;

#[derive(Clone)]
pub struct Store(pub PgPool);

#[derive(Debug, sqlx::FromRow)]
pub struct Room {
    pub id: Uuid,
    pub name: String,
    pub mode: String,
    pub status: Option<String>,
    pub end_reason: Option<String>,
    /// When the latest broadcast first went live.
    pub live_ms: Option<i64>,
    pub owner_id: Option<Uuid>,
    /// Username of the owner.
    pub owner: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ActiveBroadcast {
    pub id: Uuid,
    pub room_id: Uuid,
    pub is_cohost: bool,
    pub status: String,
    pub publisher_id: Option<String>,
    /// The publisher connected long enough ago to be listed by the media server.
    pub publisher_settled: bool,
    /// A composite started long ago but does not publish.
    pub composite_silent: bool,
}

pub enum PublishCredential<'a> {
    StreamKey(&'a str),
    Whip(&'a str),
    Composite(&'a str),
}

#[derive(Debug, sqlx::FromRow)]
pub struct Member {
    pub id: Uuid,
    pub broadcast_id: Uuid,
    pub name: String,
    pub status: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Accepted {
    Yes,
    StageFull,
    NoSuchRequest,
}

/// An ended broadcast that was live and whose files were not processed yet.
#[derive(Debug, sqlx::FromRow)]
pub struct UnrecordedBroadcast {
    pub id: Uuid,
    pub room_id: Uuid,
    pub created_ms: i64,
    pub ended_ms: i64,
    pub seconds_since_end: i64,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Recording {
    pub id: Uuid,
    pub started_ms: i64,
    /// Missing while the replay is being prepared.
    pub duration_ms: Option<i64>,
}

/// What a user did.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AuditEntry {
    pub id: i64,
    pub at_ms: i64,
    pub actor: String,
    pub action: String,
    /// Name of the room at that time.
    pub room: Option<String>,
    pub detail: Option<Value>,
}

/// What an audit entry is about.
#[derive(Default)]
pub struct Subject {
    pub room: Option<Uuid>,
    /// Adds the guest's name and new status as detail.
    pub guest: Option<Uuid>,
    pub detail: Option<Value>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Changed {
    Yes,
    /// The room has an active broadcast.
    Busy,
    NotFound,
}

/// Guests next to the streamer.
const GUEST_SEATS: i64 = 3;

pub const AUDIT_PAGE: i64 = 20;

impl Store {
    pub async fn add_audit_entry(&self, actor: &str, action: &str, subject: Subject) -> Result<()> {
        sqlx::query(
            "INSERT INTO audit_log (actor, action, room, detail) VALUES ($1, $2, (SELECT name FROM rooms WHERE id = $3),
             COALESCE($5, (SELECT jsonb_build_object('guest', name, 'status', status) FROM stage_members WHERE id = $4)))",
        )
        .bind(actor)
        .bind(action)
        .bind(subject.room)
        .bind(subject.guest)
        .bind(subject.detail)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// One page of the audit log, newest first, and the number of all entries.
    pub async fn audit_log(&self, page: u32) -> Result<(Vec<AuditEntry>, i64)> {
        let entries = sqlx::query_as(
            "SELECT id, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms, actor, action, room, detail
             FROM audit_log ORDER BY id DESC LIMIT $1 OFFSET $2",
        )
        .bind(AUDIT_PAGE)
        .bind(i64::from(page.saturating_sub(1)) * AUDIT_PAGE)
        .fetch_all(&self.0)
        .await?;
        let total = sqlx::query_scalar("SELECT count(*) FROM audit_log").fetch_one(&self.0).await?;
        Ok((entries, total))
    }

    pub async fn create_room(&self, owner: Option<Uuid>, name: &str, mode: &str, stream_key: &str) -> Result<Uuid> {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO rooms (id, name, mode, stream_key_hash, owner_id) VALUES ($1, $2, $3, $4, $5)")
            .bind(id)
            .bind(name)
            .bind(mode)
            .bind(hash(stream_key))
            .bind(owner)
            .execute(&self.0)
            .await?;
        Ok(id)
    }

    /// Lists rooms with their latest broadcast, live rooms first, then other active ones.
    pub async fn rooms(&self) -> Result<Vec<Room>> {
        sqlx::query_as(
            "SELECT r.id, r.name, r.mode, b.status, b.end_reason, (extract(epoch FROM b.live_at) * 1000)::bigint AS live_ms, r.owner_id, u.username AS owner FROM rooms r
             LEFT JOIN users u ON u.id = r.owner_id
             LEFT JOIN LATERAL (SELECT status, end_reason, live_at FROM broadcasts WHERE room_id = r.id ORDER BY created_at DESC LIMIT 1) b ON true
             WHERE r.deleted_at IS NULL ORDER BY (b.status = 'live') DESC NULLS LAST, (b.status <> 'ended') DESC NULLS LAST, r.created_at DESC LIMIT 100",
        )
        .fetch_all(&self.0)
        .await
    }

    pub async fn owns_room(&self, user: Uuid, room: Uuid) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rooms WHERE id = $1 AND owner_id = $2)")
            .bind(room)
            .bind(user)
            .fetch_one(&self.0)
            .await
    }

    pub async fn room(&self, id: Uuid) -> Result<Option<Room>> {
        sqlx::query_as(
            "SELECT r.id, r.name, r.mode, b.status, b.end_reason, (extract(epoch FROM b.live_at) * 1000)::bigint AS live_ms, r.owner_id, u.username AS owner FROM rooms r
             LEFT JOIN users u ON u.id = r.owner_id
             LEFT JOIN LATERAL (SELECT status, end_reason, live_at FROM broadcasts WHERE room_id = r.id ORDER BY created_at DESC LIMIT 1) b ON true
             WHERE r.id = $1 AND r.deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&self.0)
        .await
    }

    /// Changes the given fields. The mode cannot change during a broadcast.
    pub async fn update_room(&self, room: Uuid, name: Option<&str>, mode: Option<&str>) -> Result<Changed> {
        let mut tx = self.0.begin().await?;
        let Some(current) = lock_room(&mut tx, room).await? else { return Ok(Changed::NotFound) };
        if mode.is_some_and(|m| m != current) && has_broadcast(&mut tx, room).await? {
            return Ok(Changed::Busy);
        }
        sqlx::query("UPDATE rooms SET name = coalesce($2, name), mode = coalesce($3, mode) WHERE id = $1")
            .bind(room)
            .bind(name)
            .bind(mode)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Changed::Yes)
    }

    pub async fn delete_room(&self, room: Uuid) -> Result<Changed> {
        let mut tx = self.0.begin().await?;
        if lock_room(&mut tx, room).await?.is_none() {
            return Ok(Changed::NotFound);
        }
        if has_broadcast(&mut tx, room).await? {
            return Ok(Changed::Busy);
        }
        sqlx::query("UPDATE rooms SET deleted_at = now() WHERE id = $1").bind(room).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Changed::Yes)
    }

    pub async fn reset_stream_key(&self, room: Uuid, stream_key: &str) -> Result<bool> {
        let done = sqlx::query("UPDATE rooms SET stream_key_hash = $2 WHERE id = $1 AND deleted_at IS NULL")
            .bind(room)
            .bind(hash(stream_key))
            .execute(&self.0)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Returns `None` when the room does not exist or already has an active broadcast.
    pub async fn create_broadcast(&self, room: Uuid) -> Result<Option<Uuid>> {
        // The row lock waits for a concurrent change of the room
        sqlx::query_scalar(
            "INSERT INTO broadcasts (id, room_id) SELECT $1, id FROM rooms WHERE id = $2 AND deleted_at IS NULL FOR SHARE
             ON CONFLICT (room_id) WHERE status <> 'ended' DO NOTHING RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(room)
        .fetch_optional(&self.0)
        .await
    }

    /// Ends the active broadcast on behalf of a user; `forced` tells the owner that it was somebody else.
    pub async fn end_broadcast(&self, room: Uuid, by: Option<Uuid>) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts b SET status = 'ended', ended_at = now(), publisher_id = NULL,
                 end_reason = CASE WHEN r.owner_id IS DISTINCT FROM $2 THEN 'forced' ELSE 'stopped' END
             FROM rooms r WHERE r.id = b.room_id AND r.id = $1 AND b.status <> 'ended'",
        )
        .bind(room)
        .bind(by)
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Stores a single-use credential for the active broadcast; returns false when there is none.
    pub async fn issue_whip(&self, room: Uuid, token: &str) -> Result<bool> {
        let done = sqlx::query(
            "INSERT INTO whip_credentials (hash, broadcast_id, expires_at)
             SELECT $2, b.id, now() + interval '60 seconds' FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE b.room_id = $1 AND b.status <> 'ended' AND r.mode = 'standard'",
        )
        .bind(room)
        .bind(hash(token))
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Records the publisher when the credential fits the active broadcast of the room.
    pub async fn accept_publisher(&self, room: Uuid, client: &str, credential: PublishCredential<'_>) -> Result<bool> {
        let (sql, secret) = match credential {
            PublishCredential::StreamKey(key) => (
                "UPDATE broadcasts b SET publisher_id = $2, publisher_at = now() FROM rooms r
                 WHERE r.id = b.room_id AND r.id = $1 AND r.mode = 'standard' AND r.stream_key_hash = $3 AND b.status <> 'ended'",
                key,
            ),
            PublishCredential::Whip(token) => (
                "WITH used AS (
                     UPDATE whip_credentials SET used_at = now()
                     WHERE hash = $3 AND used_at IS NULL AND expires_at > now() RETURNING broadcast_id
                 )
                 UPDATE broadcasts b SET publisher_id = $2, publisher_at = now() FROM used
                 WHERE b.id = used.broadcast_id AND b.room_id = $1 AND b.status <> 'ended'",
                token,
            ),
            PublishCredential::Composite(key) => (
                "UPDATE broadcasts SET publisher_id = $2, publisher_at = now()
                 WHERE room_id = $1 AND composite_key_hash = $3 AND status <> 'ended'",
                key,
            ),
        };
        let done = sqlx::query(sql).bind(room).bind(client).bind(hash(secret)).execute(&self.0).await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn publisher_lost(&self, room: Uuid, client: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts SET publisher_id = NULL,
                 interrupted_at = CASE WHEN status = 'live' THEN now() ELSE interrupted_at END,
                 status = CASE WHEN status = 'live' THEN 'interrupted' ELSE status END
             WHERE room_id = $1 AND publisher_id = $2 AND status <> 'ended'",
        )
        .bind(room)
        .bind(client)
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn picture_seen(&self, broadcast: Uuid, client: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts SET status = 'live', live_at = coalesce(live_at, now()), interrupted_at = NULL
             WHERE id = $1 AND publisher_id = $2 AND status IN ('ready', 'interrupted')",
        )
        .bind(broadcast)
        .bind(client)
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn active(&self) -> Result<Vec<ActiveBroadcast>> {
        sqlx::query_as(
            "SELECT b.id, b.room_id, r.mode = 'cohost' AS is_cohost, b.status, b.publisher_id,
                 coalesce(b.publisher_at < now() - interval '3 seconds', false) AS publisher_settled,
                 b.publisher_id IS NULL AND coalesce(b.composite_at < now() - interval '20 seconds', false) AS composite_silent
             FROM broadcasts b JOIN rooms r ON r.id = b.room_id WHERE b.status <> 'ended'",
        )
        .fetch_all(&self.0)
        .await
    }

    pub async fn is_publisher(&self, stream: &str, client: &str) -> Result<bool> {
        let Ok(room) = Uuid::parse_str(stream) else { return Ok(false) };
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM broadcasts WHERE room_id = $1 AND publisher_id = $2 AND status <> 'ended')",
        )
        .bind(room)
        .bind(client)
        .fetch_one(&self.0)
        .await
    }

    /// Restarts the grace period, for time in which publishers could not return.
    pub async fn restart_grace(&self, cohost: bool) -> Result<()> {
        sqlx::query(
            "UPDATE broadcasts b SET interrupted_at = now() FROM rooms r
             WHERE r.id = b.room_id AND b.status = 'interrupted' AND (r.mode = 'cohost') = $1",
        )
        .bind(cohost)
        .execute(&self.0)
        .await?;
        Ok(())
    }

    /// Ends broadcasts that waited too long. A composite may still publish while the streamer is away.
    pub async fn end_expired(&self, cohost: bool) -> Result<Vec<Uuid>> {
        sqlx::query_scalar(
            "UPDATE broadcasts b SET status = 'ended', ended_at = now(), publisher_id = NULL,
                 end_reason = CASE WHEN b.status = 'ready' THEN 'never_started' ELSE 'publisher_lost' END
             FROM rooms r WHERE r.id = b.room_id AND (r.mode = 'cohost') = $1 AND (b.publisher_id IS NULL OR $1) AND (
                 (b.status = 'interrupted' AND b.interrupted_at < now() - interval '30 seconds')
                 OR (b.status = 'ready' AND b.created_at < now() - interval '30 minutes'))
             RETURNING b.room_id",
        )
        .bind(cohost)
        .fetch_all(&self.0)
        .await
    }

    pub async fn host_lost(&self, broadcast: Uuid) -> Result<bool> {
        let done =
            sqlx::query("UPDATE broadcasts SET status = 'interrupted', interrupted_at = now() WHERE id = $1 AND status = 'live'")
                .bind(broadcast)
                .execute(&self.0)
                .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn set_composite_key(&self, broadcast: Uuid, key: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts SET composite_key_hash = $2, composite_at = now() WHERE id = $1 AND status <> 'ended'",
        )
        .bind(broadcast)
        .bind(hash(key))
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Returns the active co-host broadcast of the room.
    pub async fn stage(&self, room: Uuid) -> Result<Option<Uuid>> {
        sqlx::query_scalar(
            "SELECT b.id FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE b.room_id = $1 AND b.status <> 'ended' AND r.mode = 'cohost'",
        )
        .bind(room)
        .fetch_optional(&self.0)
        .await
    }

    /// Returns `None` when too many requests are waiting.
    pub async fn request_seat(&self, broadcast: Uuid, user: Option<Uuid>, name: &str, secret: &str) -> Result<Option<Uuid>> {
        sqlx::query_scalar(
            "INSERT INTO stage_members (id, broadcast_id, name, secret_hash, user_id) SELECT $1, $2, $3, $4, $5
             WHERE (SELECT count(*) FROM stage_members WHERE broadcast_id = $2 AND status = 'requested') < 50 RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(broadcast)
        .bind(name)
        .bind(hash(secret))
        .bind(user)
        .fetch_optional(&self.0)
        .await
    }

    /// Finds a request by its secret, as long as the broadcast is active.
    pub async fn member(&self, id: Uuid, secret: &str) -> Result<Option<Member>> {
        sqlx::query_as(
            "SELECT m.id, m.broadcast_id, m.name, m.status FROM stage_members m JOIN broadcasts b ON b.id = m.broadcast_id
             WHERE m.id = $1 AND m.secret_hash = $2 AND b.status <> 'ended'",
        )
        .bind(id)
        .bind(hash(secret))
        .fetch_optional(&self.0)
        .await
    }

    /// Lists waiting requests and guests on stage.
    pub async fn members(&self, broadcast: Uuid) -> Result<Vec<Member>> {
        sqlx::query_as(
            "SELECT id, broadcast_id, name, status FROM stage_members
             WHERE broadcast_id = $1 AND status IN ('requested', 'accepted') ORDER BY created_at",
        )
        .bind(broadcast)
        .fetch_all(&self.0)
        .await
    }

    pub async fn accept_member(&self, broadcast: Uuid, member: Uuid) -> Result<Accepted> {
        let mut tx = self.0.begin().await?;
        // Locking the broadcast makes concurrent decisions wait for each other
        sqlx::query("SELECT 1 FROM broadcasts WHERE id = $1 FOR UPDATE").bind(broadcast).execute(&mut *tx).await?;
        let seated: i64 =
            sqlx::query_scalar("SELECT count(*) FROM stage_members WHERE broadcast_id = $1 AND status = 'accepted'")
                .bind(broadcast)
                .fetch_one(&mut *tx)
                .await?;
        if seated >= GUEST_SEATS {
            return Ok(Accepted::StageFull);
        }
        let done = sqlx::query(
            "UPDATE stage_members SET status = 'accepted', seen_at = now() WHERE id = $1 AND broadcast_id = $2 AND status = 'requested'",
        )
        .bind(member)
        .bind(broadcast)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(if done.rows_affected() == 1 { Accepted::Yes } else { Accepted::NoSuchRequest })
    }

    /// Rejects a waiting request or takes a guest off the stage.
    pub async fn dismiss_member(&self, broadcast: Uuid, member: Uuid) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE stage_members SET status = CASE WHEN status = 'requested' THEN 'rejected' ELSE 'removed' END
             WHERE id = $1 AND broadcast_id = $2 AND status IN ('requested', 'accepted')",
        )
        .bind(member)
        .bind(broadcast)
        .execute(&self.0)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    pub async fn leave_stage(&self, member: Uuid) -> Result<()> {
        sqlx::query("UPDATE stage_members SET status = 'left' WHERE id = $1 AND status IN ('requested', 'accepted')")
            .bind(member)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Records who is on stage and returns everyone who holds a seat. Guests absent for 60 s lose theirs.
    pub async fn update_seats(&self, broadcast: Uuid, present: &[Uuid], restart_absence: bool) -> Result<Vec<Uuid>> {
        sqlx::query(
            "UPDATE stage_members SET
                 status = CASE WHEN $3 OR id = ANY ($2) OR seen_at > now() - interval '60 seconds' THEN 'accepted' ELSE 'left' END,
                 seen_at = CASE WHEN $3 OR id = ANY ($2) THEN now() ELSE seen_at END
             WHERE broadcast_id = $1 AND status = 'accepted'",
        )
        .bind(broadcast)
        .bind(present)
        .bind(restart_absence)
        .execute(&self.0)
        .await?;
        sqlx::query_scalar("SELECT id FROM stage_members WHERE broadcast_id = $1 AND status = 'accepted'")
            .bind(broadcast)
            .fetch_all(&self.0)
            .await
    }

    pub async fn unrecorded_broadcasts(&self) -> Result<Vec<UnrecordedBroadcast>> {
        sqlx::query_as(
            "SELECT b.id, b.room_id, (extract(epoch FROM b.created_at) * 1000)::bigint AS created_ms,
                 (extract(epoch FROM b.ended_at) * 1000)::bigint AS ended_ms,
                 extract(epoch FROM now() - b.ended_at)::bigint AS seconds_since_end
             FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE b.status = 'ended' AND b.live_at IS NOT NULL AND r.deleted_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM recordings WHERE broadcast_id = b.id)
             ORDER BY b.ended_at",
        )
        .fetch_all(&self.0)
        .await
    }

    pub async fn save_recording(&self, broadcast: Uuid, status: &str, duration_ms: i64, size_bytes: i64) -> Result<()> {
        sqlx::query("INSERT INTO recordings (broadcast_id, status, duration_ms, size_bytes) VALUES ($1, $2, $3, $4)")
            .bind(broadcast)
            .bind(status)
            .bind(duration_ms)
            .bind(size_bytes)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    /// Lists replays of a room, latest first, including those being prepared.
    pub async fn recordings(&self, room: Uuid) -> Result<Vec<Recording>> {
        sqlx::query_as(
            "SELECT b.id, (extract(epoch FROM b.live_at) * 1000)::bigint AS started_ms, r.duration_ms
             FROM broadcasts b LEFT JOIN recordings r ON r.broadcast_id = b.id
             WHERE b.room_id = $1 AND b.status = 'ended' AND b.live_at IS NOT NULL
                 AND (r.broadcast_id IS NULL OR (r.status = 'ready' AND r.deleted_at IS NULL))
             ORDER BY b.live_at DESC LIMIT 100",
        )
        .bind(room)
        .fetch_all(&self.0)
        .await
    }

    /// Lists recordings whose files must go: the room was deleted or the retention period is over.
    pub async fn expired_recordings(&self, keep_days: u16) -> Result<Vec<Uuid>> {
        sqlx::query_scalar(
            "SELECT c.broadcast_id FROM recordings c JOIN broadcasts b ON b.id = c.broadcast_id JOIN rooms r ON r.id = b.room_id
             WHERE c.deleted_at IS NULL AND (r.deleted_at IS NOT NULL OR b.ended_at < now() - make_interval(days => $1))",
        )
        .bind(i32::from(keep_days))
        .fetch_all(&self.0)
        .await
    }

    pub async fn recording_deleted(&self, broadcast: Uuid) -> Result<()> {
        sqlx::query("UPDATE recordings SET deleted_at = now() WHERE broadcast_id = $1").bind(broadcast).execute(&self.0).await?;
        Ok(())
    }

    /// Returns those of the given rooms that were deleted.
    pub async fn deleted_rooms(&self, rooms: &[Uuid]) -> Result<Vec<Uuid>> {
        sqlx::query_scalar("SELECT id FROM rooms WHERE id = ANY ($1) AND deleted_at IS NOT NULL")
            .bind(rooms)
            .fetch_all(&self.0)
            .await
    }

    pub async fn is_active_stage(&self, name: &str) -> Result<bool> {
        let Ok(id) = Uuid::parse_str(name) else { return Ok(false) };
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM broadcasts WHERE id = $1 AND status <> 'ended')")
            .bind(id)
            .fetch_one(&self.0)
            .await
    }
}

/// Keeps broadcasts from starting until the transaction ends. Returns the mode of the room.
async fn lock_room(tx: &mut PgConnection, room: Uuid) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT mode FROM rooms WHERE id = $1 AND deleted_at IS NULL FOR UPDATE")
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
