//! Replays of ended broadcasts.

use uuid::Uuid;

use super::{Result, Store};

/// An ended broadcast that was live and whose files were not processed yet.
#[derive(Debug, sqlx::FromRow)]
pub struct UnrecordedBroadcast {
    pub id: Uuid,
    pub room_id: Uuid,
    pub created_ms: i64,
    pub ended_ms: i64,
    pub seconds_since_end: i64,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Recording {
    pub id: Uuid,
    pub room_id: Uuid,
    pub started_ms: i64,
    /// Missing while the replay is being prepared.
    pub duration_ms: Option<i64>,
}

impl Store {
    pub(super) async fn load_recordings(&self) -> Result<Vec<Recording>> {
        sqlx::query_as(
            "SELECT b.id, b.room_id, (extract(epoch FROM b.live_at) * 1000)::bigint AS started_ms, c.duration_ms
             FROM broadcasts b JOIN rooms r ON r.id = b.room_id LEFT JOIN recordings c ON c.broadcast_id = b.id
             WHERE b.status = 'ended' AND b.live_at IS NOT NULL AND r.deleted_at IS NULL
                 AND (c.broadcast_id IS NULL OR (c.duration_ms IS NOT NULL AND c.deleted_at IS NULL))
             ORDER BY b.live_at DESC",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Lists replays of a room, latest first, including those being prepared.
    pub fn recordings(&self, room: Uuid) -> Vec<Recording> {
        self.memory().recordings.get(&room).cloned().unwrap_or_default()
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
        .fetch_all(&self.pool)
        .await
    }

    /// Without a duration, the broadcast has no usable recording.
    pub async fn save_recording(&self, broadcast: Uuid, duration_ms: Option<i64>) -> Result<()> {
        sqlx::query("INSERT INTO recordings (broadcast_id, duration_ms) VALUES ($1, $2)")
            .bind(broadcast)
            .bind(duration_ms)
            .execute(&self.pool)
            .await?;
        self.after_change().await;
        Ok(())
    }

    /// Lists recordings whose files must go: the room was deleted or the retention period is over.
    pub async fn expired_recordings(&self, keep_days: u16) -> Result<Vec<Uuid>> {
        sqlx::query_scalar(
            "SELECT c.broadcast_id FROM recordings c JOIN broadcasts b ON b.id = c.broadcast_id JOIN rooms r ON r.id = b.room_id
             WHERE c.deleted_at IS NULL AND (r.deleted_at IS NOT NULL OR b.ended_at < now() - make_interval(days => $1))",
        )
        .bind(i32::from(keep_days))
        .fetch_all(&self.pool)
        .await
    }

    pub async fn recording_deleted(&self, broadcast: Uuid) -> Result<()> {
        sqlx::query("UPDATE recordings SET deleted_at = now() WHERE broadcast_id = $1")
            .bind(broadcast)
            .execute(&self.pool)
            .await?;
        self.after_change().await;
        Ok(())
    }

    /// Returns those of the given rooms that were deleted.
    pub async fn deleted_rooms(&self, rooms: &[Uuid]) -> Result<Vec<Uuid>> {
        sqlx::query_scalar("SELECT id FROM rooms WHERE id = ANY ($1) AND deleted_at IS NOT NULL")
            .bind(rooms)
            .fetch_all(&self.pool)
            .await
    }
}
