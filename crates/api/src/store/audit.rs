//! What users did.

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::{Result, Store};

/// Entries on one page.
pub const AUDIT_PAGE: i64 = 20;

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

impl Subject {
    pub fn room(room: Uuid) -> Self {
        Self { room: Some(room), ..Self::default() }
    }

    pub fn detail(detail: Value) -> Self {
        Self { detail: Some(detail), ..Self::default() }
    }

    pub fn with(self, detail: Value) -> Self {
        Self { detail: Some(detail), ..self }
    }
}

impl Store {
    pub async fn add_audit_entry(&self, actor: &str, action: &str, subject: Subject) -> Result<()> {
        sqlx::query(
            "INSERT INTO audit_log (actor, action, room, detail) VALUES ($1, $2, (SELECT name FROM rooms WHERE id = $3),
             COALESCE($5, (SELECT jsonb_build_object('guest', u.username, 'status', m.status)
                 FROM stage_members m JOIN users u ON u.id = m.user_id WHERE m.id = $4)))",
        )
        .bind(actor)
        .bind(action)
        .bind(subject.room)
        .bind(subject.guest)
        .bind(subject.detail)
        .execute(&self.pool)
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
        .fetch_all(&self.pool);
        let total = sqlx::query_scalar("SELECT count(*) FROM audit_log").fetch_one(&self.pool);
        tokio::try_join!(entries, total)
    }
}
