//! The life of a broadcast and the credentials for publishing it.

use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    kit::credential::hash,
    modules::{
        account::User,
        audit::{Subject, record, record_by},
        notification::{Event, duration_text},
        room::end_announcement,
    },
    store::{Result, Store},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Status {
    /// Has never been live.
    Ready,
    Live,
    /// Was live and waits for its publisher or streamer.
    Interrupted,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum EndReason {
    /// By the owner of the room.
    Stopped,
    /// By somebody else.
    Forced,
    NeverStarted,
    PublisherLost,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ActiveBroadcast {
    pub id: Uuid,
    pub room_id: Uuid,
    pub is_cohost: bool,
    pub status: Status,
    pub publisher_id: Option<String>,
    /// The publisher connected long enough ago to be listed by the media server.
    pub publisher_settled: bool,
    /// A composite started long ago but does not publish.
    pub composite_silent: bool,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Ended {
    pub room_id: Uuid,
    pub reason: EndReason,
    /// Time since it first went live.
    pub duration_ms: Option<i64>,
}

pub enum PublishCredential<'a> {
    StreamKey(&'a str),
    Whip(&'a str),
    Composite(&'a str),
}

/// Ends those of the broadcasts that have not ended yet. The caller has locked them.
pub(crate) async fn end_broadcasts(tx: &mut PgConnection, ids: &[Uuid], reason: EndReason) -> Result<Vec<Ended>> {
    sqlx::query_as(
        "UPDATE broadcasts SET status = 'ended', ended_at = now(), end_reason = $2, publisher_id = NULL
         WHERE id = ANY ($1) AND status <> 'ended'
         RETURNING room_id, end_reason AS reason, (extract(epoch FROM now() - live_at) * 1000)::bigint AS duration_ms",
    )
    .bind(ids)
    .bind(reason)
    .fetch_all(tx)
    .await
}

impl Store {
    /// Returns `None` when the room does not exist, or it or another room of its owner has an active broadcast.
    pub async fn create_broadcast(&self, room: Uuid, by: Option<&User>) -> Result<Option<Uuid>> {
        let mut tx = self.pool.begin().await?;
        // The row lock waits for a concurrent change of the room
        let created = sqlx::query_scalar(
            "INSERT INTO broadcasts (id, room_id, owner_id) SELECT $1, id, owner_id FROM rooms WHERE id = $2 AND deleted_at IS NULL FOR SHARE
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(room)
        .fetch_optional(&mut *tx)
        .await?;
        if created.is_some() {
            record_by(&mut tx, by, "broadcast.start", Subject::room(room)).await?;
        }
        tx.commit().await?;
        self.after_change().await;
        Ok(created)
    }

    /// Ends the active broadcast on behalf of a user; `forced` tells the owner that it was somebody else.
    pub async fn end_broadcast(&self, room: Uuid, by: &User) -> Result<Option<Ended>> {
        let mut tx = self.pool.begin().await?;
        let active: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT b.id, r.owner_id FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE r.id = $1 AND b.status <> 'ended' FOR UPDATE OF b",
        )
        .bind(room)
        .fetch_optional(&mut *tx)
        .await?;
        let ended = match active {
            Some((id, owner)) => {
                let reason = if owner == Some(by.id) { EndReason::Stopped } else { EndReason::Forced };
                end_broadcasts(&mut tx, &[id], reason).await?
            }
            None => vec![],
        };
        for broadcast in &ended {
            record(&mut tx, Some(by), "broadcast.end", Subject::ended(broadcast)).await?;
        }
        self.commit_ends(tx, &ended).await?;
        self.after_change().await;
        self.mark_ends(&ended).await;
        Ok(ended.into_iter().next())
    }

    /// Marks the end in the chats, stores the figures and notifies, except for broadcasts that nobody saw.
    pub(crate) async fn mark_ends(&self, ended: &[Ended]) {
        if ended.iter().any(|broadcast| broadcast.duration_ms.is_some()) {
            self.store_figures().await;
        }
        for broadcast in ended {
            let Some(duration) = broadcast.duration_ms else { continue };
            self.mark_chat(broadcast.room_id, "ended").await;
            let reason = match broadcast.reason {
                EndReason::Stopped => "主播结束",
                EndReason::Forced => "管理员停止",
                EndReason::NeverStarted | EndReason::PublisherLost => "中断后没有恢复",
            };
            self.announce(Event::End, broadcast.room_id, Some(format!("{reason}，时长 {}", duration_text(duration))));
        }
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

    /// Stores a single-use credential for the active broadcast; returns false when there is none.
    pub async fn issue_whip(&self, room: Uuid, token: &str) -> Result<bool> {
        sqlx::query("DELETE FROM whip_credentials WHERE expires_at < now()").execute(&self.pool).await?;
        let done = sqlx::query(
            "INSERT INTO whip_credentials (hash, broadcast_id, expires_at)
             SELECT $2, b.id, now() + interval '60 seconds' FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE b.room_id = $1 AND b.status <> 'ended' AND r.mode = 'standard'",
        )
        .bind(room)
        .bind(hash(token))
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Records the publisher when the credential fits the active broadcast of the room.
    pub async fn accept_publisher(&self, room: Uuid, client: &str, credential: PublishCredential<'_>) -> Result<bool> {
        let (source, sql, secret) = match credential {
            PublishCredential::StreamKey(key) => (
                Some("software"),
                "UPDATE broadcasts b SET publisher_id = $2, publisher_at = now() FROM rooms r
                 WHERE r.id = b.room_id AND r.id = $1 AND r.mode = 'standard' AND r.stream_key_hash = $3 AND b.status <> 'ended'",
                key,
            ),
            PublishCredential::Whip(token) => (
                Some("browser"),
                "WITH used AS (DELETE FROM whip_credentials WHERE hash = $3 AND expires_at > now() RETURNING broadcast_id)
                 UPDATE broadcasts b SET publisher_id = $2, publisher_at = now() FROM used
                 WHERE b.id = used.broadcast_id AND b.room_id = $1 AND b.status <> 'ended'",
                token,
            ),
            // The service starts composites itself
            PublishCredential::Composite(key) => (
                None,
                "UPDATE broadcasts SET publisher_id = $2, publisher_at = now()
                 WHERE room_id = $1 AND composite_key_hash = $3 AND status <> 'ended'",
                key,
            ),
        };
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(sql).bind(room).bind(client).bind(hash(secret)).execute(&mut *tx).await?;
        let is_accepted = done.rows_affected() == 1;
        if let Some(source) = source.filter(|_| is_accepted) {
            record(&mut tx, None, "broadcast.connect", Subject::room(room).with(json!({ "source": source }))).await?;
        }
        tx.commit().await?;
        Ok(is_accepted)
    }

    pub async fn publisher_lost(&self, room: Uuid, client: &str) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let was_live: Option<bool> = sqlx::query_scalar(
            "WITH old AS (
                 SELECT id, status FROM broadcasts WHERE room_id = $1 AND publisher_id = $2 AND status <> 'ended' FOR UPDATE
             )
             UPDATE broadcasts b SET publisher_id = NULL,
                 interrupted_at = CASE WHEN old.status = 'live' THEN now() ELSE b.interrupted_at END,
                 status = CASE WHEN old.status = 'live' THEN 'interrupted' ELSE old.status END
             FROM old WHERE b.id = old.id RETURNING old.status = 'live'",
        )
        .bind(room)
        .bind(client)
        .fetch_optional(&mut *tx)
        .await?;
        if was_live == Some(true) {
            record(&mut tx, None, "broadcast.interrupt", Subject::room(room)).await?;
        }
        tx.commit().await?;
        if was_live.is_some() {
            self.after_change().await;
        }
        if was_live == Some(true) {
            self.announce(Event::Interrupt, room, None);
        }
        Ok(was_live.is_some())
    }

    pub async fn picture_seen(&self, broadcast: Uuid, client: &str) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let first: Option<(Uuid, bool)> = sqlx::query_as(
            "WITH old AS (
                 SELECT id, live_at FROM broadcasts
                 WHERE id = $1 AND publisher_id = $2 AND status IN ('ready', 'interrupted') FOR UPDATE
             )
             UPDATE broadcasts b SET status = 'live', live_at = coalesce(old.live_at, now()), interrupted_at = NULL
             FROM old WHERE b.id = old.id RETURNING b.room_id, old.live_at IS NULL",
        )
        .bind(broadcast)
        .bind(client)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((room, is_first)) = first else { return Ok(false) };
        if is_first {
            end_announcement(&mut tx, room).await?;
        }
        record(&mut tx, None, if is_first { "broadcast.live" } else { "broadcast.resume" }, Subject::room(room)).await?;
        tx.commit().await?;
        self.after_change().await;
        if is_first {
            self.mark_chat(room, "live").await;
        }
        self.announce(if is_first { Event::Live } else { Event::Resume }, room, None);
        Ok(true)
    }

    pub async fn host_lost(&self, broadcast: Uuid) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let room: Option<Uuid> = sqlx::query_scalar(
            "UPDATE broadcasts SET status = 'interrupted', interrupted_at = now() WHERE id = $1 AND status = 'live' RETURNING room_id",
        )
        .bind(broadcast)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(room) = room else { return Ok(false) };
        record(&mut tx, None, "broadcast.interrupt", Subject::room(room)).await?;
        tx.commit().await?;
        self.after_change().await;
        self.announce(Event::Interrupt, room, None);
        Ok(true)
    }

    pub async fn active(&self) -> Result<Vec<ActiveBroadcast>> {
        sqlx::query_as(
            "SELECT b.id, b.room_id, r.mode = 'cohost' AS is_cohost, b.status, b.publisher_id,
                 coalesce(b.publisher_at < now() - interval '3 seconds', false) AS publisher_settled,
                 b.publisher_id IS NULL AND coalesce(b.composite_at < now() - interval '20 seconds', false) AS composite_silent
             FROM broadcasts b JOIN rooms r ON r.id = b.room_id WHERE b.status <> 'ended'",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Restarts the grace period, for time in which publishers could not return.
    pub async fn restart_grace(&self, only_cohost: bool) -> Result<()> {
        sqlx::query(
            "UPDATE broadcasts b SET interrupted_at = now() FROM rooms r
             WHERE r.id = b.room_id AND b.status = 'interrupted' AND (r.mode = 'cohost' OR NOT $1)",
        )
        .bind(only_cohost)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Ends broadcasts that waited too long. A composite may still publish while the streamer is
    /// away.
    pub async fn end_expired(&self, with_cohost: bool) -> Result<Vec<Ended>> {
        let mut tx = self.pool.begin().await?;
        let expired: Vec<(Uuid, Status)> = sqlx::query_as(
            "SELECT b.id, b.status FROM broadcasts b JOIN rooms r ON r.id = b.room_id
             WHERE CASE r.mode WHEN 'cohost' THEN $1 ELSE b.publisher_id IS NULL END AND (
                 (b.status = 'interrupted' AND b.interrupted_at < now() - interval '30 seconds')
                 OR (b.status = 'ready' AND b.created_at < now() - interval '30 minutes'))
             FOR UPDATE OF b",
        )
        .bind(with_cohost)
        .fetch_all(&mut *tx)
        .await?;
        if expired.is_empty() {
            return Ok(vec![]);
        }
        let (unused, lost): (Vec<_>, Vec<_>) = expired.into_iter().partition(|(_, status)| *status == Status::Ready);
        let mut ended = vec![];
        for (group, reason) in [(unused, EndReason::NeverStarted), (lost, EndReason::PublisherLost)] {
            let ids: Vec<Uuid> = group.into_iter().map(|(id, _)| id).collect();
            ended.extend(end_broadcasts(&mut tx, &ids, reason).await?);
        }
        for broadcast in &ended {
            record(&mut tx, None, "broadcast.end", Subject::ended(broadcast)).await?;
        }
        self.commit_ends(tx, &ended).await?;
        self.after_change().await;
        self.mark_ends(&ended).await;
        Ok(ended)
    }

    pub async fn set_composite_key(&self, broadcast: Uuid, key: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts SET composite_key_hash = $2, composite_at = now() WHERE id = $1 AND status <> 'ended'",
        )
        .bind(broadcast)
        .bind(hash(key))
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }
}
