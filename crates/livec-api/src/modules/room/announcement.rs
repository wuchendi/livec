//! The announced time of the next broadcast, and the reminder before it.

use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use tokio::time::sleep;
use uuid::Uuid;

use super::Room;
use crate::{
    app::App,
    kit::credential::unix_ms,
    modules::{
        account::User,
        audit::{Subject, record},
        notification::Event,
    },
    store::{Result, Store},
};

const INTERVAL: Duration = Duration::from_secs(5);
const REMIND_BEFORE_MS: i64 = 10 * 60_000;
/// How long after its time an announcement is shown.
const SHOWN_AFTER_MS: i64 = 3_600_000;

#[derive(Debug, Serialize)]
pub struct Announcement {
    pub at_ms: i64,
    /// May be empty.
    pub text: String,
}

impl Room {
    /// What people may see at a time.
    pub fn announcement(&self, now_ms: i64) -> Option<Announcement> {
        let at_ms = self.announced_ms.filter(|at_ms| now_ms < at_ms + SHOWN_AFTER_MS)?;
        Some(Announcement { at_ms, text: self.announcement.clone() })
    }

    fn needs_reminder(&self, now_ms: i64) -> bool {
        let is_soon = |at_ms| now_ms < at_ms && at_ms <= now_ms + REMIND_BEFORE_MS;
        !self.is_reminded && !self.is_active() && self.announced_ms.is_some_and(is_soon)
    }
}

/// Reminds of announced broadcasts until the service stops. Does not need the media servers.
pub async fn remind(app: &App) {
    // Waits first, so that browsers are back after a restart
    while app.stop.run_until_cancelled(sleep(INTERVAL)).await.is_some() {
        if let Err(error) = app.store.send_reminders().await {
            tracing::warn!(%error, "reminders not sent, will retry");
        }
    }
}

/// The first picture of a broadcast ends the announcement, unless it is for more than an hour later.
pub(crate) async fn end_announcement(tx: &mut PgConnection, room: Uuid) -> Result<()> {
    sqlx::query(
        "UPDATE rooms SET announced_for = NULL, announcement = '', is_reminded = false
         WHERE id = $1 AND announced_for <= now() + interval '1 hour'",
    )
    .bind(room)
    .execute(tx)
    .await?;
    Ok(())
}

impl Store {
    /// Replaces the announcement of the room. Another time gets a reminder of its own, unless it is too close for one.
    /// Returns false when there is no such room.
    pub async fn set_announcement(&self, room: Uuid, at_ms: i64, text: &str, by: &User) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(
            "UPDATE rooms r SET announced_for = new.at, announcement = $3,
                 is_reminded = CASE WHEN r.announced_for = new.at THEN r.is_reminded
                     ELSE new.at <= now() + $4 * interval '1 millisecond' END
             FROM (SELECT timestamptz 'epoch' + $2 * interval '1 millisecond' AS at) new
             WHERE r.id = $1 AND r.deleted_at IS NULL",
        )
        .bind(room)
        .bind(at_ms)
        .bind(text)
        .bind(REMIND_BEFORE_MS)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        let detail = json!({ "at_ms": at_ms, "text": text });
        record(&mut tx, Some(by), "room.announce", Subject::room(room).with(detail)).await?;
        tx.commit().await?;
        self.after_change().await;
        Ok(true)
    }

    /// Does nothing without an announcement.
    pub async fn remove_announcement(&self, room: Uuid, by: &User) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(
            "UPDATE rooms SET announced_for = NULL, announcement = '', is_reminded = false
             WHERE id = $1 AND deleted_at IS NULL AND announced_for IS NOT NULL",
        )
        .bind(room)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 1 {
            record(&mut tx, Some(by), "room.unannounce", Subject::room(room)).await?;
        }
        tx.commit().await?;
        self.after_change().await;
        Ok(())
    }

    /// Reminds of the broadcasts that are announced for the next 10 minutes, each once. The mark is stored first, so a crash
    /// can lose a reminder but never repeat it. Asks the database only when the memory copy has one that is due.
    pub async fn send_reminders(&self) -> Result<()> {
        let now_ms = unix_ms();
        if !self.memory().iter().any(|room| room.needs_reminder(now_ms)) {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        let due: Vec<(Uuid, String, i32)> = sqlx::query_as(
            "UPDATE rooms r SET is_reminded = true
             WHERE NOT is_reminded AND deleted_at IS NULL
                 AND announced_for > now() AND announced_for <= now() + $1 * interval '1 millisecond'
                 AND NOT EXISTS (SELECT 1 FROM broadcasts WHERE room_id = r.id AND status <> 'ended')
             RETURNING id, announcement, ceil(extract(epoch FROM announced_for - now()) / 60)::integer",
        )
        .bind(REMIND_BEFORE_MS)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        self.after_change().await;
        for (room, text, minutes) in due {
            let text = if text.is_empty() { text } else { format!("，{text}") };
            self.announce(Event::Remind, room, Some(format!("还有 {minutes} 分钟{text}")));
        }
        Ok(())
    }
}
