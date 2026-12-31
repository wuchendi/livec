//! Stored meetings, without what happens in their sessions.

use serde::Serialize;
use serde_json::{Map, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::service::end_open_session;
use crate::{
    error::ApiError,
    kit::credential::hash,
    modules::{
        account::User,
        audit::{Subject, record},
    },
    store::{Result, Store},
};

/// Stands first in every name of a guest. No username contains a space, so nobody without an account passes for a user, and a
/// long name does not hide it.
const GUEST_MARK: &str = "访客";

/// A meeting as one user sees it.
#[derive(sqlx::FromRow)]
pub struct Meeting {
    pub id: Uuid,
    pub name: String,
    pub password_hash: Option<String>,
    pub creator_id: Option<Uuid>,
    /// Username of the creator.
    pub creator: Option<String>,
    pub has_people: bool,
    /// The user is there.
    pub is_present: bool,
}

/// A meeting in the list.
#[derive(Serialize, sqlx::FromRow)]
pub struct MeetingEntry {
    id: Uuid,
    name: String,
    creator: Option<String>,
    has_password: bool,
    /// Number of people who are there.
    people: i64,
}

/// What the rules need, read with the lock on the meeting.
#[derive(sqlx::FromRow)]
pub struct Locked {
    pub name: String,
    pub password_hash: Option<String>,
    pub creator_id: Option<Uuid>,
}

/// Who manages a meeting needs no password. `has_pass` tells whether the user knew the one with this hash.
fn admits(user: Option<&User>, creator: Option<Uuid>, password_hash: Option<&str>, has_pass: impl Fn(&str) -> bool) -> bool {
    user.is_some_and(|user| user.can_manage(creator)) || password_hash.is_none_or(has_pass)
}

impl Meeting {
    pub fn admits(&self, user: Option<&User>, has_pass: impl Fn(&str) -> bool) -> bool {
        admits(user, self.creator_id, self.password_hash.as_deref(), has_pass)
    }
}

impl Locked {
    pub fn admits(&self, user: &User, has_pass: impl Fn(&str) -> bool) -> bool {
        admits(Some(user), self.creator_id, self.password_hash.as_deref(), has_pass)
    }
}

/// Makes every other change of the meeting, its session and the stays wait until the transaction ends.
pub(super) async fn lock_meeting(tx: &mut PgConnection, id: Uuid) -> std::result::Result<Locked, ApiError> {
    let sql = "SELECT name, password_hash, creator_id FROM meetings WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE";
    sqlx::query_as(sql).bind(id).fetch_optional(tx).await?.ok_or(ApiError::NO_MEETING)
}

async fn lock_managed(tx: &mut PgConnection, id: Uuid, user: &User) -> std::result::Result<Locked, ApiError> {
    let meeting = lock_meeting(tx, id).await?;
    if user.can_manage(meeting.creator_id) { Ok(meeting) } else { Err(ApiError::FORBIDDEN) }
}

impl Store {
    /// Lists the meetings of a user, or all, newest first.
    pub(super) async fn meetings(&self, creator: Option<Uuid>) -> Result<Vec<MeetingEntry>> {
        sqlx::query_as(
            "SELECT m.id, m.name, u.username AS creator, m.password_hash IS NOT NULL AS has_password,
                 (SELECT count(*) FROM meeting_sessions s JOIN meeting_stays y ON y.session_id = s.id
                  WHERE s.meeting_id = m.id AND s.ended_at IS NULL AND y.status = 'present') AS people
             FROM meetings m LEFT JOIN users u ON u.id = m.creator_id
             WHERE m.deleted_at IS NULL AND ($1 IS NULL OR m.creator_id = $1) ORDER BY m.created_at DESC, m.id",
        )
        .bind(creator)
        .fetch_all(&self.pool)
        .await
    }

    pub(super) async fn meeting(&self, id: Uuid, user: Option<Uuid>) -> Result<Option<Meeting>> {
        sqlx::query_as(
            "SELECT m.id, m.name, m.password_hash, m.creator_id, u.username AS creator,
                 count(y.id) > 0 AS has_people, coalesce(bool_or(y.user_id = $2), false) AS is_present
             FROM meetings m LEFT JOIN users u ON u.id = m.creator_id
             LEFT JOIN meeting_sessions s ON s.meeting_id = m.id AND s.ended_at IS NULL
             LEFT JOIN meeting_stays y ON y.session_id = s.id AND y.status = 'present'
             WHERE m.id = $1 AND m.deleted_at IS NULL GROUP BY m.id, u.id",
        )
        .bind(id)
        .bind(user)
        .fetch_optional(&self.pool)
        .await
    }

    pub(super) async fn create_meeting(&self, creator: &User, name: &str, password_hash: Option<&str>) -> Result<Uuid> {
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO meetings (id, creator_id, name, password_hash) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(creator.id)
            .bind(name)
            .bind(password_hash)
            .execute(&mut *tx)
            .await?;
        let detail = json!({ "name": name, "has_password": password_hash.is_some() });
        record(&mut tx, Some(creator), "meeting.create", Subject::meeting(id).with(detail)).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Adds somebody without an account, who proves it later with the token.
    pub(super) async fn create_guest(&self, meeting: Uuid, name: &str, token: &str) -> std::result::Result<(), ApiError> {
        let created = sqlx::query(
            "WITH meeting AS (SELECT id FROM meetings WHERE id = $2 AND deleted_at IS NULL),
             guest AS (INSERT INTO users (id, username, role) SELECT $1, $3, 'guest' FROM meeting RETURNING id)
             INSERT INTO guests (token_hash, user_id, meeting_id) SELECT $4, guest.id, meeting.id FROM guest, meeting",
        )
        .bind(Uuid::new_v4())
        .bind(meeting)
        .bind(format!("{GUEST_MARK} {name}"))
        .bind(hash(token))
        .execute(&self.pool)
        .await?;
        if created.rows_affected() == 1 { Ok(()) } else { Err(ApiError::NO_MEETING) }
    }

    /// The guest of the meeting with this token.
    pub(crate) async fn guest(&self, meeting: Uuid, token: &str) -> Result<Option<User>> {
        sqlx::query_as(
            "SELECT u.id, u.username, u.role FROM guests g JOIN users u ON u.id = g.user_id
             WHERE g.token_hash = $1 AND g.meeting_id = $2 AND u.banned_at IS NULL",
        )
        .bind(hash(token))
        .bind(meeting)
        .fetch_optional(&self.pool)
        .await
    }

    /// Deletes the guests whose last session ended more than a day ago, or who never joined one.
    pub async fn delete_old_guests(&self) -> Result<()> {
        sqlx::query(
            "DELETE FROM users u WHERE u.role = 'guest' AND u.created_at < now() - interval '1 day' AND NOT EXISTS (
                 SELECT 1 FROM meeting_stays y JOIN meeting_sessions s ON s.id = y.session_id
                 WHERE y.user_id = u.id AND (s.ended_at IS NULL OR s.ended_at > now() - interval '1 day'))",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Missing values stay as they are; the inner one is missing to remove the password. Nobody who is there is interrupted.
    pub(super) async fn update_meeting(
        &self,
        id: Uuid,
        name: Option<&str>,
        password_hash: Option<Option<&str>>,
        by: &User,
    ) -> std::result::Result<(), ApiError> {
        let mut tx = self.pool.begin().await?;
        let old = lock_managed(&mut tx, id, by).await?;
        let new_name = name.unwrap_or(&old.name);
        let new_password = password_hash.unwrap_or(old.password_hash.as_deref());
        sqlx::query("UPDATE meetings SET name = $2, password_hash = $3 WHERE id = $1")
            .bind(id)
            .bind(new_name)
            .bind(new_password)
            .execute(&mut *tx)
            .await?;
        let mut changes = Map::new();
        if new_name != old.name {
            changes.insert("name".into(), json!([old.name, new_name]));
        }
        if new_password.is_some() != old.password_hash.is_some() {
            changes.insert("has_password".into(), json!([old.password_hash.is_some(), new_password.is_some()]));
        }
        let is_password_reset = password_hash.is_some_and(|hash| hash.is_some());
        if !changes.is_empty() || is_password_reset {
            let mut detail = json!({ "changes": changes });
            if is_password_reset {
                detail["is_password_reset"] = json!(true);
            }
            record(&mut tx, Some(by), "meeting.update", Subject::meeting(id).with(detail)).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Also ends the session.
    pub(super) async fn delete_meeting(&self, id: Uuid, by: &User) -> std::result::Result<(), ApiError> {
        let mut tx = self.pool.begin().await?;
        lock_managed(&mut tx, id, by).await?;
        end_open_session(&mut tx, id, Some(by)).await?;
        sqlx::query("UPDATE meetings SET deleted_at = now() WHERE id = $1").bind(id).execute(&mut *tx).await?;
        record(&mut tx, Some(by), "meeting.delete", Subject::meeting(id)).await?;
        self.commit_stays(tx).await?;
        Ok(())
    }
}
