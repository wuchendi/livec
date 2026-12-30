//! Processed and unprocessed recordings, and clips.

use serde_json::json;
use sqlx::{FromRow, Row};
use uuid::Uuid;

use crate::{
    modules::{
        account::User,
        audit::{Subject, record, record_by},
        notification::{Event, duration_text},
    },
    store::{Result, Store},
};

/// An ended broadcast that was live and whose files were not processed yet.
#[derive(Debug, FromRow)]
pub struct UnrecordedBroadcast {
    pub id: Uuid,
    pub room_id: Uuid,
    pub created_ms: i64,
    pub ended_ms: i64,
    pub seconds_since_end: i64,
}

/// A recording whose files must go.
#[derive(Debug, FromRow)]
pub struct ExpiredRecording {
    pub id: Uuid,
    pub room_id: Uuid,
    pub is_room_deleted: bool,
}

/// A room with recorded files.
#[derive(Debug, FromRow)]
pub struct RawRoom {
    pub id: Uuid,
    pub is_deleted: bool,
    /// Whether a broadcast is not ended or not processed yet.
    pub is_needed: bool,
}

#[derive(Clone, Debug, FromRow)]
pub struct Recording {
    pub id: Uuid,
    pub started_ms: i64,
    /// Missing while the replay is being prepared.
    pub duration_ms: Option<i64>,
    /// In the order of the replay, including those that wait or failed.
    #[sqlx(skip)]
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, FromRow)]
pub struct Clip {
    pub id: Uuid,
    pub name: String,
    /// Where it was wanted to start in the replay.
    pub start_ms: i64,
    /// Missing until it is made.
    pub duration_ms: Option<i64>,
    pub is_failed: bool,
}

/// A range of a replay.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub start_ms: i64,
    pub end_ms: i64,
}

/// A clip without a result.
#[derive(Debug, FromRow)]
pub struct WaitingClip {
    pub id: Uuid,
    pub room_id: Uuid,
    pub broadcast_id: Uuid,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NewClip {
    Added(Uuid),
    /// The replay is gone.
    NoReplay,
    /// The replay has the most clips that it may have.
    TooMany,
    /// The most clips of the room that may wait already do.
    Busy,
}

/// Something that plays and can become an MP4 file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Replay(Uuid),
    Clip(Uuid),
}

const MAX_CLIPS: i64 = 50;
const MAX_WAITING: i64 = 5;

impl Store {
    /// Lists replays of a room, latest first, including those being prepared.
    pub async fn recordings(&self, room: Uuid) -> Result<Vec<Recording>> {
        let cell = self.replays().entry(room).or_default().clone();
        cell.get_or_try_init(|| self.load_recordings(room)).await.cloned()
    }

    async fn load_recordings(&self, room: Uuid) -> Result<Vec<Recording>> {
        let mut recordings: Vec<Recording> = sqlx::query_as(
            "SELECT b.id, (extract(epoch FROM b.live_at) * 1000)::bigint AS started_ms, c.duration_ms
             FROM broadcasts b JOIN rooms r ON r.id = b.room_id LEFT JOIN recordings c ON c.broadcast_id = b.id
             WHERE b.room_id = $1 AND b.status = 'ended' AND b.live_at IS NOT NULL AND r.deleted_at IS NULL
                 AND (c.broadcast_id IS NULL OR (c.duration_ms IS NOT NULL AND c.deleted_at IS NULL))
             ORDER BY b.live_at DESC",
        )
        .bind(room)
        .fetch_all(&self.pool)
        .await?;
        let clips = sqlx::query(
            "SELECT c.broadcast_id, c.id, c.name, c.start_ms, c.duration_ms, c.is_failed
             FROM clips c JOIN broadcasts b ON b.id = c.broadcast_id WHERE b.room_id = $1 ORDER BY c.start_ms, c.created_at, c.id",
        );
        for row in clips.bind(room).fetch_all(&self.pool).await? {
            let broadcast: Uuid = row.try_get("broadcast_id")?;
            if let Some(recording) = recordings.iter_mut().find(|recording| recording.id == broadcast) {
                recording.clips.push(Clip::from_row(&row)?);
            }
        }
        Ok(recordings)
    }

    /// Finds a finished replay or clip of a room.
    pub async fn media(&self, room: Uuid, id: Uuid) -> Result<Option<Media>> {
        Ok(self.recordings(room).await?.iter().find_map(|recording| {
            if recording.id == id && recording.duration_ms.is_some() {
                return Some(Media::Replay(id));
            }
            recording.clips.iter().any(|clip| clip.id == id && clip.duration_ms.is_some()).then_some(Media::Clip(id))
        }))
    }

    /// Adds a clip that waits to be made.
    pub async fn create_clip(&self, room: Uuid, replay: Uuid, name: &str, range: Range, by: Option<&User>) -> Result<NewClip> {
        let mut tx = self.pool.begin().await?;
        // Others count the clips of the room only after this one
        let locked = sqlx::query(
            "SELECT 1 FROM recordings c JOIN broadcasts b ON b.id = c.broadcast_id JOIN rooms r ON r.id = b.room_id
             WHERE b.id = $1 AND r.id = $2 AND c.duration_ms IS NOT NULL AND c.deleted_at IS NULL AND r.deleted_at IS NULL
             FOR UPDATE OF r, c",
        );
        if locked.bind(replay).bind(room).fetch_optional(&mut *tx).await?.is_none() {
            return Ok(NewClip::NoReplay);
        }
        let (all, waiting): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE c.broadcast_id = $1),
                 count(*) FILTER (WHERE c.duration_ms IS NULL AND NOT c.is_failed)
             FROM clips c JOIN broadcasts b ON b.id = c.broadcast_id WHERE b.room_id = $2",
        )
        .bind(replay)
        .bind(room)
        .fetch_one(&mut *tx)
        .await?;
        if all >= MAX_CLIPS {
            return Ok(NewClip::TooMany);
        }
        if waiting >= MAX_WAITING {
            return Ok(NewClip::Busy);
        }
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO clips (id, broadcast_id, name, start_ms, end_ms) VALUES ($1, $2, $3, $4, $5)")
            .bind(id)
            .bind(replay)
            .bind(name)
            .bind(range.start_ms)
            .bind(range.end_ms)
            .execute(&mut *tx)
            .await?;
        let detail = json!({ "name": name, "start_ms": range.start_ms, "end_ms": range.end_ms });
        record_by(&mut tx, by, "clip.create", Subject::room(room).with(detail)).await?;
        self.commit_replays(tx, &[room]).await?;
        Ok(NewClip::Added(id))
    }

    /// Returns false when the room has no such clip.
    pub async fn rename_clip(&self, room: Uuid, clip: Uuid, name: &str, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let old: Option<String> = sqlx::query_scalar(
            "SELECT c.name FROM clips c JOIN broadcasts b ON b.id = c.broadcast_id WHERE c.id = $1 AND b.room_id = $2
             FOR UPDATE OF c",
        )
        .bind(clip)
        .bind(room)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(old) = old else { return Ok(false) };
        if old != name {
            sqlx::query("UPDATE clips SET name = $2 WHERE id = $1").bind(clip).bind(name).execute(&mut *tx).await?;
            let detail = json!({ "changes": { "name": [old, name] } });
            record_by(&mut tx, by, "clip.rename", Subject::room(room).with(detail)).await?;
        }
        self.commit_replays(tx, &[room]).await?;
        Ok(true)
    }

    /// Closes a clip at once; the cleanup deletes its files. Returns false when the room has no such clip.
    pub async fn delete_clip(&self, room: Uuid, clip: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let name: Option<String> = sqlx::query_scalar(
            "DELETE FROM clips c USING broadcasts b WHERE c.id = $1 AND b.id = c.broadcast_id AND b.room_id = $2
             RETURNING c.name",
        )
        .bind(clip)
        .bind(room)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(name) = name else { return Ok(false) };
        record_by(&mut tx, by, "clip.delete", Subject::room(room).with(json!({ "name": name }))).await?;
        self.commit_replays(tx, &[room]).await?;
        Ok(true)
    }

    /// The clip that has waited longest.
    pub async fn waiting_clip(&self) -> Result<Option<WaitingClip>> {
        sqlx::query_as(
            "SELECT c.id, b.room_id, c.broadcast_id, c.start_ms, c.end_ms
             FROM clips c JOIN recordings d ON d.broadcast_id = c.broadcast_id
             JOIN broadcasts b ON b.id = c.broadcast_id JOIN rooms r ON r.id = b.room_id
             WHERE c.duration_ms IS NULL AND NOT c.is_failed AND d.deleted_at IS NULL AND r.deleted_at IS NULL
             ORDER BY c.created_at, c.id LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
    }

    /// Without a duration, the clip could not be made. Does nothing when it was deleted meanwhile.
    pub async fn finish_clip(&self, clip: &WaitingClip, duration_ms: Option<i64>) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE clips SET duration_ms = $2, is_failed = $2 IS NULL WHERE id = $1")
            .bind(clip.id)
            .bind(duration_ms)
            .execute(&mut *tx)
            .await?;
        self.commit_replays(tx, &[clip.room_id]).await
    }

    /// Returns those of the given ids that a clip or a replay still has.
    pub async fn existing_media(&self, ids: &[Uuid]) -> Result<Vec<Uuid>> {
        sqlx::query_scalar(
            "SELECT id FROM clips WHERE id = ANY ($1)
             UNION ALL SELECT broadcast_id FROM recordings WHERE broadcast_id = ANY ($1) AND deleted_at IS NULL",
        )
        .bind(ids)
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

    /// Without a duration, the broadcast has no usable recording. `missing_parts` could not be converted.
    pub async fn save_recording(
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
        self.commit_replays(tx, &[broadcast.room_id]).await?;
        let missing = (missing_parts > 0).then(|| format!("缺少片段 {missing_parts} 个"));
        let details: Vec<String> = duration_ms.map(|d| format!("时长 {}", duration_text(d))).into_iter().chain(missing).collect();
        let event = if duration_ms.is_some() { Event::ReplayReady } else { Event::ReplayFail };
        self.announce(event, broadcast.room_id, (!details.is_empty()).then(|| details.join("，")));
        Ok(())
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

    /// Also deletes the clips of the recording.
    pub async fn recording_deleted(&self, recording: &ExpiredRecording) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let had_replay = sqlx::query_scalar(
            "UPDATE recordings SET deleted_at = now() WHERE broadcast_id = $1 RETURNING duration_ms IS NOT NULL",
        );
        let had_replay: bool = had_replay.bind(recording.id).fetch_one(&mut *tx).await?;
        sqlx::query("DELETE FROM clips WHERE broadcast_id = $1").bind(recording.id).execute(&mut *tx).await?;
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
