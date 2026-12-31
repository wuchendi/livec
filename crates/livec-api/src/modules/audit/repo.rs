//! Entries of the audit log.

use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    kit::client::Client,
    modules::{
        account::{Role, User},
        broadcast::Ended,
    },
    store::{Result, Store},
};

/// Entries on one page.
pub const PAGE: i64 = 20;
/// Entries hold addresses of people, so they do not stay forever.
const KEEP_DAYS: i32 = 180;

/// Texts are copies, as they were at that time.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AuditEntry {
    pub id: i64,
    pub at_ms: i64,
    /// Missing for what the service did by itself, and for refused sign-ins.
    pub actor: Option<String>,
    pub actor_role: Option<Role>,
    /// Kind and event, such as `room.create`.
    pub action: String,
    pub room_id: Option<Uuid>,
    /// The name and creator of a meeting are in `room` and `room_owner`.
    pub meeting_id: Option<Uuid>,
    pub room: Option<String>,
    pub room_owner: Option<String>,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: Option<Uuid>,
    pub detail: Option<Value>,
}

/// What an audit entry is about.
#[derive(Default)]
pub struct Subject {
    room: Option<Uuid>,
    meeting: Option<Uuid>,
    chat: Option<Uuid>,
    guest: Option<Uuid>,
    detail: Option<Value>,
}

impl Subject {
    pub fn room(room: Uuid) -> Self {
        Self { room: Some(room), ..Self::default() }
    }

    pub fn meeting(meeting: Uuid) -> Self {
        Self { meeting: Some(meeting), ..Self::default() }
    }

    /// The room or meeting of the chat.
    pub fn chat(chat: Uuid) -> Self {
        Self { chat: Some(chat), ..Self::default() }
    }

    /// The room of the guest, with the guest's name and new status as detail.
    pub fn guest(member: Uuid) -> Self {
        Self { guest: Some(member), ..Self::default() }
    }

    pub fn detail(detail: Value) -> Self {
        Self { detail: Some(detail), ..Self::default() }
    }

    pub fn ended(broadcast: &Ended) -> Self {
        let detail = json!({ "reason": broadcast.reason, "duration_ms": broadcast.duration_ms });
        Self::room(broadcast.room_id).with(detail)
    }

    pub fn with(self, detail: Value) -> Self {
        Self { detail: Some(detail), ..self }
    }
}

macro_rules! matching {
    () => {
        " FROM audit_log WHERE ($1::text IS NULL OR split_part(action, '.', 1) = $1)
             AND ($2::text IS NULL OR strpos(lower(concat_ws(' ', actor, room, room_owner, ip, detail->>'user', detail->>'guest')),
                 lower($2)) > 0)"
    };
}

/// Records what a user or, without one, the service did. Belongs in the transaction of the change, after its statements,
/// because the entry shows the state after the change.
pub(crate) async fn record(tx: &mut PgConnection, actor: Option<&User>, action: &str, subject: Subject) -> Result<()> {
    let name = actor.map(|user| &user.username);
    let (room, meeting) = (subject.room.map(tracing::field::display), subject.meeting.map(tracing::field::display));
    let chat = subject.chat.map(tracing::field::display);
    tracing::info!(actor = name, action, room, meeting, chat, "audit");
    let client = Client::current();
    sqlx::query(
        "INSERT INTO audit_log (actor, actor_role, action, room_id, meeting_id, room, room_owner, ip, user_agent, request_id, detail)
         SELECT $1, $2, $3, r.id, t.id, COALESCE(r.name, t.name), o.username, $4, $5, $6,
             COALESCE($7, CASE WHEN m.id IS NOT NULL THEN jsonb_build_object('guest', g.username, 'status', m.status) END)
         FROM (VALUES (1)) one
         LEFT JOIN stage_members m ON m.id = $8 LEFT JOIN users g ON g.id = m.user_id
         LEFT JOIN broadcasts b ON b.id = m.broadcast_id
         LEFT JOIN meeting_sessions s ON s.id = $11
         LEFT JOIN rooms r ON r.id = COALESCE($9, b.room_id, $11) LEFT JOIN meetings t ON t.id = COALESCE($10, s.meeting_id)
         LEFT JOIN users o ON o.id = COALESCE(r.owner_id, t.creator_id)",
    )
    .bind(name)
    .bind(actor.map(|user| user.role))
    .bind(action)
    .bind(client.ip.map(|ip| ip.to_string()))
    .bind(client.user_agent)
    .bind(client.request_id)
    .bind(subject.detail)
    .bind(subject.guest)
    .bind(subject.room)
    .bind(subject.meeting)
    .bind(subject.chat)
    .execute(tx)
    .await?;
    Ok(())
}

/// Records what a user did, and nothing without one.
pub(crate) async fn record_by(tx: &mut PgConnection, by: Option<&User>, action: &str, subject: Subject) -> Result<()> {
    if by.is_some() { record(tx, by, action, subject).await } else { Ok(()) }
}

impl Store {
    /// Records what changes nothing in the database, so a failure is only logged.
    pub async fn audit(&self, actor: Option<&User>, action: &str, subject: Subject) {
        let result = async { record(&mut *self.pool.acquire().await?, actor, action, subject).await };
        if let Err(error) = result.await {
            tracing::error!(%error, action, "audit entry not saved");
        }
    }

    /// One page of the entries of a kind that contain a text, newest first, and the number of all of them.
    pub async fn audit_log(&self, page: u32, kind: Option<&str>, search: Option<&str>) -> Result<(Vec<AuditEntry>, i64)> {
        let entries = sqlx::query_as(concat!(
            "SELECT id, (extract(epoch FROM created_at) * 1000)::bigint AS at_ms, actor, actor_role, action,
                 room_id, meeting_id, room, room_owner, ip, user_agent, request_id, detail",
            matching!(),
            " ORDER BY id DESC LIMIT $3 OFFSET $4"
        ))
        .bind(kind)
        .bind(search)
        .bind(PAGE)
        .bind(i64::from(page.saturating_sub(1)) * PAGE)
        .fetch_all(&self.pool);
        let total = sqlx::query_scalar(concat!("SELECT count(*)", matching!())).bind(kind).bind(search).fetch_one(&self.pool);
        tokio::try_join!(entries, total)
    }

    pub async fn delete_old_audit_entries(&self) -> Result<()> {
        sqlx::query("DELETE FROM audit_log WHERE created_at < now() - make_interval(days => $1)")
            .bind(KEEP_DAYS)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
