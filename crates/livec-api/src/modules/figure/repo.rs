//! Stored figures of broadcasts.

use std::collections::BTreeMap;

use serde::Serialize;
use uuid::Uuid;

use super::Minute;
use crate::store::{Result, Store};

/// An ended broadcast that was live.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct BroadcastFigures {
    pub id: Uuid,
    pub started_ms: i64,
    pub duration_ms: i64,
    /// Most people online at once.
    pub peak: i32,
    /// Time that all people together watched.
    pub watched_ms: i64,
}

#[derive(Debug, Serialize)]
pub struct Course {
    #[serde(flatten)]
    pub figures: BroadcastFigures,
    /// The peak of each minute from the first to the last, and nothing for those in which the service was down.
    pub points: Vec<Option<i32>>,
}

impl Store {
    pub(super) async fn add_minutes(&self, minutes: &BTreeMap<(Uuid, i32), Minute>) -> Result<()> {
        let (broadcasts, numbers): (Vec<Uuid>, Vec<i32>) = minutes.keys().copied().unzip();
        let (peaks, watched): (Vec<i32>, Vec<i64>) = minutes.values().map(|minute| (minute.peak, minute.watched_ms)).unzip();
        sqlx::query(
            "INSERT INTO broadcast_minutes AS m (broadcast_id, minute, peak, watched_ms)
             SELECT * FROM unnest($1::uuid[], $2::integer[], $3::integer[], $4::bigint[])
             ON CONFLICT (broadcast_id, minute) DO UPDATE
                 SET peak = greatest(m.peak, excluded.peak), watched_ms = m.watched_ms + excluded.watched_ms",
        )
        .bind(broadcasts)
        .bind(numbers)
        .bind(peaks)
        .bind(watched)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The latest 100 broadcasts of the room, newest first, or only the given one.
    pub async fn broadcast_figures(&self, room: Uuid, only: Option<Uuid>) -> Result<Vec<BroadcastFigures>> {
        sqlx::query_as(
            "SELECT b.id, (extract(epoch FROM b.live_at) * 1000)::bigint AS started_ms,
                 (extract(epoch FROM b.ended_at - b.live_at) * 1000)::bigint AS duration_ms, m.peak, m.watched_ms
             FROM (
                 SELECT * FROM broadcasts
                 WHERE room_id = $1 AND status = 'ended' AND live_at IS NOT NULL AND ($2 IS NULL OR id = $2)
                 ORDER BY created_at DESC LIMIT 100
             ) b
             CROSS JOIN LATERAL (
                 SELECT coalesce(max(peak), 0) AS peak, coalesce(sum(watched_ms), 0)::bigint AS watched_ms
                 FROM broadcast_minutes WHERE broadcast_id = b.id
             ) m
             ORDER BY b.created_at DESC",
        )
        .bind(room)
        .bind(only)
        .fetch_all(&self.pool)
        .await
    }

    /// Returns `None` when the room has no such broadcast that was live and ended.
    pub async fn course(&self, room: Uuid, broadcast: Uuid) -> Result<Option<Course>> {
        let Some(figures) = self.broadcast_figures(room, Some(broadcast)).await?.pop() else { return Ok(None) };
        let points = sqlx::query_scalar(
            "SELECT m.peak FROM generate_series(0, $2::bigint / 60000) AS minutes (number)
             LEFT JOIN broadcast_minutes m ON m.broadcast_id = $1 AND m.minute = minutes.number ORDER BY minutes.number",
        )
        .bind(broadcast)
        .bind(figures.duration_ms)
        .fetch_all(&self.pool)
        .await?;
        Ok(Some(Course { figures, points }))
    }
}
