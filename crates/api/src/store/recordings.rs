//! Replays of ended broadcasts.

use serde_json::json;
use uuid::Uuid;

use super::{Result, Store, Subject, record};

/// An ended broadcast that was live and whose files were not processed yet.
#[derive(Debug, sqlx::FromRow)]
pub struct UnrecordedBroadcast {
    pub id: Uuid,
    pub room_id: Uuid,
    pub created_ms: i64,
    pub ended_ms: i64,
    pub seconds_since_end: i64,
}

/// A recording whose files must go.
#[derive(Debug, sqlx::FromRow)]
pub struct ExpiredRecording {
    pub id: Uuid,
    pub room_id: Uuid,
    pub is_room_deleted: bool,
}

/// A room with recorded files.
#[derive(Debug, sqlx::FromRow)]
pub struct RawRoom {
    pub id: Uuid,
    pub is_deleted: bool,
    /// Whether a broadcast is not ended or not processed yet.
    pub is_needed: bool,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Recording {
    pub id: Uuid,
    pub started_ms: i64,
    /// Missing while the replay is being prepared.
    pub duration_ms: Option<i64>,
}

impl Store {
    /// Lists replays of a room, latest first, including those being prepared.
    pub async fn recordings(&self, room: Uuid) -> Result<Vec<Recording>> {
        let cell = self.replays().entry(room).or_default().clone();
        cell.get_or_try_init(|| self.load_recordings(room)).await.cloned()
    }

    async fn load_recordings(&self, room: Uuid) -> Result<Vec<Recording>> {
        sqlx::query_as(
            "SELECT b.id, (extract(epoch FROM b.live_at) * 1000)::bigint AS started_ms, c.duration_ms
             FROM broadcasts b JOIN rooms r ON r.id = b.room_id LEFT JOIN recordings c ON c.broadcast_id = b.id
             WHERE b.room_id = $1 AND b.status = 'ended' AND b.live_at IS NOT NULL AND r.deleted_at IS NULL
                 AND (c.broadcast_id IS NULL OR (c.duration_ms IS NOT NULL AND c.deleted_at IS NULL))
             ORDER BY b.live_at DESC",
        )
        .bind(room)
        .fetch_all(&self.pool)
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
        .fetch_all(&self.pool)
        .await
    }

    /// Without a duration, the broadcast has no usable recording.
    pub async fn save_recording(&self, broadcast: &UnrecordedBroadcast, duration_ms: Option<i64>) -> Result<()> {
        self.save_incomplete_recording(broadcast, duration_ms, 0).await
    }

    /// Like `save_recording`, with the number of parts that could not be converted.
    pub async fn save_incomplete_recording(
        &self,
        broadcast: &UnrecordedBroadcast,
        duration_ms: Option<i64>,
        missing_parts: usize,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO recordings (broadcast_id, duration_ms) VALUES ($1, $2)")
            .bind(broadcast.id)
            .bind(duration_ms)
            .execute(&mut *tx)
            .await?;
        let room = Subject::room(broadcast.room_id);
        let (action, subject) = match (duration_ms, missing_parts) {
            (Some(duration), 0) => ("replay.ready", room.with(json!({ "duration_ms": duration }))),
            (Some(duration), missing) => {
                ("replay.ready", room.with(json!({ "duration_ms": duration, "missing_parts": missing })))
            }
            (None, 0) => ("replay.fail", room),
            (None, missing) => ("replay.fail", room.with(json!({ "missing_parts": missing }))),
        };
        record(&mut tx, None, action, subject).await?;
        self.commit_replays(tx, &[broadcast.room_id]).await
    }

    /// Lists recordings whose files must go: the room was deleted or the retention period is over.
    pub async fn expired_recordings(&self, keep_days: u16) -> Result<Vec<ExpiredRecording>> {
        sqlx::query_as(
            "SELECT b.id, r.id AS room_id, r.deleted_at IS NOT NULL AS is_room_deleted
             FROM recordings c JOIN broadcasts b ON b.id = c.broadcast_id JOIN rooms r ON r.id = b.room_id
             WHERE c.deleted_at IS NULL AND (r.deleted_at IS NOT NULL OR b.ended_at < now() - make_interval(days => $1))",
        )
        .bind(i32::from(keep_days))
        .fetch_all(&self.pool)
        .await
    }

    pub async fn recording_deleted(&self, recording: &ExpiredRecording) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let had_replay = sqlx::query_scalar(
            "UPDATE recordings SET deleted_at = now() WHERE broadcast_id = $1 RETURNING duration_ms IS NOT NULL",
        );
        let had_replay: bool = had_replay.bind(recording.id).fetch_one(&mut *tx).await?;
        if had_replay {
            let reason = if recording.is_room_deleted { "room_deleted" } else { "expired" };
            record(&mut tx, None, "replay.delete", Subject::room(recording.room_id).with(json!({ "reason": reason }))).await?;
        }
        self.commit_replays(tx, &[recording.room_id]).await
    }

    /// Tells what may happen to the recorded files of the given rooms.
    pub async fn raw_rooms(&self, rooms: &[Uuid]) -> Result<Vec<RawRoom>> {
        sqlx::query_as(
            "SELECT r.id, r.deleted_at IS NOT NULL AS is_deleted, EXISTS (
                 SELECT 1 FROM broadcasts b LEFT JOIN recordings c ON c.broadcast_id = b.id
                 WHERE b.room_id = r.id
                     AND (b.status <> 'ended' OR (b.live_at IS NOT NULL AND c.broadcast_id IS NULL))
             ) AS is_needed
             FROM rooms r WHERE r.id = ANY ($1)",
        )
        .bind(rooms)
        .fetch_all(&self.pool)
        .await
    }

    /// Returns those of the given broadcasts that will never be processed, because their room was deleted before.
    pub async fn abandoned_broadcasts(&self, broadcasts: &[Uuid]) -> Result<Vec<Uuid>> {
        sqlx::query_scalar(
            "SELECT b.id FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE b.id = ANY ($1) AND r.deleted_at IS NOT NULL
                 AND NOT EXISTS (SELECT 1 FROM recordings WHERE broadcast_id = b.id)",
        )
        .bind(broadcasts)
        .fetch_all(&self.pool)
        .await
    }
}
