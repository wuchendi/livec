//! The life of a broadcast and the credentials for publishing it.

use uuid::Uuid;

use super::{Result, Store};
use crate::credential::hash;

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

impl Store {
    /// Returns `None` when the room does not exist, or it or another room of its owner has an active broadcast.
    pub async fn create_broadcast(&self, room: Uuid) -> Result<Option<Uuid>> {
        // The row lock waits for a concurrent change of the room
        let created = sqlx::query_scalar(
            "INSERT INTO broadcasts (id, room_id, owner_id) SELECT $1, id, owner_id FROM rooms WHERE id = $2 AND deleted_at IS NULL FOR SHARE
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(room)
        .fetch_optional(&self.pool)
        .await?;
        self.after_change().await;
        Ok(created)
    }

    /// Ends the active broadcast on behalf of a user; `forced` tells the owner that it was somebody else.
    pub async fn end_broadcast(&self, room: Uuid, by: Uuid) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts b SET status = 'ended', ended_at = now(), publisher_id = NULL,
                 end_reason = CASE WHEN r.owner_id IS DISTINCT FROM $2 THEN 'forced' ELSE 'stopped' END
             FROM rooms r WHERE r.id = b.room_id AND r.id = $1 AND b.status <> 'ended'",
        )
        .bind(room)
        .bind(by)
        .execute(&self.pool)
        .await?;
        self.after_change().await;
        Ok(done.rows_affected() == 1)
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
        let (sql, secret) = match credential {
            PublishCredential::StreamKey(key) => (
                "UPDATE broadcasts b SET publisher_id = $2, publisher_at = now() FROM rooms r
                 WHERE r.id = b.room_id AND r.id = $1 AND r.mode = 'standard' AND r.stream_key_hash = $3 AND b.status <> 'ended'",
                key,
            ),
            PublishCredential::Whip(token) => (
                "WITH used AS (DELETE FROM whip_credentials WHERE hash = $3 AND expires_at > now() RETURNING broadcast_id)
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
        let done = sqlx::query(sql).bind(room).bind(client).bind(hash(secret)).execute(&self.pool).await?;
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
        .execute(&self.pool)
        .await?;
        self.changed_one(done.rows_affected()).await
    }

    pub async fn picture_seen(&self, broadcast: Uuid, client: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE broadcasts SET status = 'live', live_at = coalesce(live_at, now()), interrupted_at = NULL
             WHERE id = $1 AND publisher_id = $2 AND status IN ('ready', 'interrupted')",
        )
        .bind(broadcast)
        .bind(client)
        .execute(&self.pool)
        .await?;
        self.changed_one(done.rows_affected()).await
    }

    pub async fn host_lost(&self, broadcast: Uuid) -> Result<bool> {
        let done =
            sqlx::query("UPDATE broadcasts SET status = 'interrupted', interrupted_at = now() WHERE id = $1 AND status = 'live'")
                .bind(broadcast)
                .execute(&self.pool)
                .await?;
        self.changed_one(done.rows_affected()).await
    }

    /// Late and repeated events change nothing and need no refresh.
    async fn changed_one(&self, rows: u64) -> Result<bool> {
        if rows == 1 {
            self.after_change().await;
        }
        Ok(rows == 1)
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

    /// Ends broadcasts that waited too long and gives their rooms. A composite may still publish while the streamer is
    /// away.
    pub async fn end_expired(&self, with_cohost: bool) -> Result<Vec<Uuid>> {
        let ended: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE broadcasts b SET status = 'ended', ended_at = now(), publisher_id = NULL,
                 end_reason = CASE WHEN b.status = 'ready' THEN 'never_started' ELSE 'publisher_lost' END
             FROM rooms r WHERE r.id = b.room_id
                 AND CASE r.mode WHEN 'cohost' THEN $1 ELSE b.publisher_id IS NULL END AND (
                     (b.status = 'interrupted' AND b.interrupted_at < now() - interval '30 seconds')
                     OR (b.status = 'ready' AND b.created_at < now() - interval '30 minutes'))
             RETURNING b.room_id",
        )
        .bind(with_cohost)
        .fetch_all(&self.pool)
        .await?;
        if !ended.is_empty() {
            self.after_change().await;
        }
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
