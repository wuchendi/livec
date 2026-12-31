//! Stored reports.

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    modules::{
        account::User,
        audit::{Subject, record_by},
        notification::Event,
    },
    store::{Result, Store},
};

/// Reports on one page.
pub const PAGE: i64 = 20;
/// As long as the audit log.
const KEEP_DAYS: i32 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Kind {
    Room,
    Meeting,
    Message,
    User,
}

/// What a report is about.
#[derive(Clone, Copy)]
pub enum Target {
    /// The room or meeting itself.
    Place,
    Message(i64),
    /// Somebody who wrote in the chat, or was in the session of the meeting.
    User(Uuid),
}

/// What an admin did about a report.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Outcome {
    Acted,
    Dismissed,
}

pub enum Settled {
    Yes,
    /// Somebody was faster.
    Before,
    NotFound,
}

/// Names and texts are copies, as they were at that time.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Report {
    pub id: i64,
    pub at_ms: i64,
    pub kind: Kind,
    pub room_id: Option<Uuid>,
    /// The name of a meeting is in `room`.
    pub meeting_id: Option<Uuid>,
    pub room: String,
    /// The reported person, or the author of the reported message. Missing once the user is deleted.
    pub user_id: Option<Uuid>,
    pub username: Option<String>,
    pub message_id: Option<i64>,
    pub message: Option<String>,
    /// Missing once the user is deleted.
    pub reporter_id: Option<Uuid>,
    pub reporter: String,
    pub reason: String,
    pub settled_ms: Option<i64>,
    pub settled_by: Option<String>,
    pub outcome: Option<Outcome>,
}

impl Store {
    /// Returns false when the target is not in the chat, which belongs to a `place`: a room or a meeting.
    pub(super) async fn add_report(&self, chat: Uuid, place: Kind, target: Target, reason: &str, by: &User) -> Result<bool> {
        let is_meeting = place == Kind::Meeting;
        let (kind, name, message, user) = match target {
            Target::Place => (place, if is_meeting { "会议" } else { "房间" }, None, None),
            Target::Message(id) => (Kind::Message, "消息", Some(id), None),
            Target::User(id) => (Kind::User, "用户", None, Some(id)),
        };
        let mut tx = self.pool.begin().await?;
        let added: Option<(String, Option<String>)> = sqlx::query_as(
            "INSERT INTO reports (kind, chat_id, room, user_id, username, message_id, message, reporter_id, reporter, reason)
             SELECT $2, c.id, coalesce(r.name, t.name), coalesce(m.user_id, u.id), coalesce(m.username, u.username), m.id, m.text, $5, $6, $7
             FROM chats c LEFT JOIN rooms r ON r.id = c.id
             LEFT JOIN meeting_sessions s ON s.id = c.id LEFT JOIN meetings t ON t.id = s.meeting_id
             LEFT JOIN messages m ON m.id = $3 AND m.chat_id = c.id AND m.kind = 'message'
             LEFT JOIN users u ON u.id = $4 AND (EXISTS (SELECT 1 FROM messages WHERE chat_id = c.id AND user_id = u.id)
                 OR EXISTS (SELECT 1 FROM meeting_stays WHERE session_id = c.id AND user_id = u.id))
             WHERE c.id = $1 AND ($3 IS NULL OR m.id IS NOT NULL) AND ($4 IS NULL OR u.id IS NOT NULL)
             RETURNING room, username",
        )
        .bind(chat)
        .bind(kind)
        .bind(message)
        .bind(user)
        .bind(by.id)
        .bind(&by.username)
        .bind(reason)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((place_name, username)) = added else { return Ok(false) };
        let detail = json!({ "kind": kind, "user": username });
        record_by(&mut tx, Some(by), "report.create", Subject::chat(chat).with(detail)).await?;
        tx.commit().await?;
        let detail = format!("举报{name}：{reason}");
        if is_meeting {
            self.announce_in_meeting(Event::Report, &place_name, &detail);
        } else {
            self.announce(Event::Report, chat, Some(detail));
        }
        Ok(true)
    }

    /// One page of the reports, newest first, and the number of all of them.
    pub(super) async fn reports(&self, page: u32, is_settled: Option<bool>) -> Result<(Vec<Report>, i64)> {
        let reports = sqlx::query_as(
            "SELECT p.id, (extract(epoch FROM p.created_at) * 1000)::bigint AS at_ms, p.kind, r.id AS room_id, s.meeting_id, p.room,
                 p.user_id, p.username, p.message_id, p.message, p.reporter_id, p.reporter, p.reason,
                 (extract(epoch FROM p.settled_at) * 1000)::bigint AS settled_ms, p.settled_by, p.outcome
             FROM reports p LEFT JOIN rooms r ON r.id = p.chat_id LEFT JOIN meeting_sessions s ON s.id = p.chat_id
             WHERE $1 IS NULL OR (p.settled_at IS NOT NULL) = $1 ORDER BY p.id DESC LIMIT $2 OFFSET $3",
        )
        .bind(is_settled)
        .bind(PAGE)
        .bind(i64::from(page.saturating_sub(1)) * PAGE)
        .fetch_all(&self.pool);
        let total = sqlx::query_scalar("SELECT count(*) FROM reports WHERE $1 IS NULL OR (settled_at IS NOT NULL) = $1")
            .bind(is_settled)
            .fetch_one(&self.pool);
        tokio::try_join!(reports, total)
    }

    pub(super) async fn settle_report(&self, id: i64, outcome: Outcome, by: &User) -> Result<Settled> {
        let mut tx = self.pool.begin().await?;
        let settled: Option<(Uuid, Kind, Option<String>)> = sqlx::query_as(
            "UPDATE reports SET settled_at = now(), settled_by = $2, outcome = $3 WHERE id = $1 AND settled_at IS NULL
             RETURNING chat_id, kind, username",
        )
        .bind(id)
        .bind(&by.username)
        .bind(outcome)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((chat, kind, username)) = settled else {
            let exists = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM reports WHERE id = $1)");
            return Ok(if exists.bind(id).fetch_one(&mut *tx).await? { Settled::Before } else { Settled::NotFound });
        };
        let detail = json!({ "kind": kind, "user": username, "outcome": outcome });
        record_by(&mut tx, Some(by), "report.settle", Subject::chat(chat).with(detail)).await?;
        tx.commit().await?;
        Ok(Settled::Yes)
    }

    pub async fn delete_old_reports(&self) -> Result<()> {
        sqlx::query("DELETE FROM reports WHERE created_at < now() - make_interval(days => $1)")
            .bind(KEEP_DAYS)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
