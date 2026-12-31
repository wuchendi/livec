//! Users and their sessions.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::service::{Result, hash_password, is_password};
use crate::{
    kit::credential::hash,
    modules::{
        audit::{Subject, record, record_by},
        broadcast::{EndReason, Ended, end_broadcasts},
        meeting::take_stays,
        stage::take_seats,
    },
    store::Store,
};

pub const SESSION_DAYS: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Role {
    /// Without an account, for one meeting. Nobody can be given this role.
    #[serde(skip_deserializing)]
    Guest,
    /// Watches and asks to join a stage.
    Viewer,
    /// Also creates rooms and manages the own ones.
    Streamer,
    /// Manages every room and user.
    Admin,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub role: Role,
}

impl User {
    pub fn can_manage(&self, room_owner: Option<Uuid>) -> bool {
        match self.role {
            Role::Guest | Role::Viewer => false,
            Role::Streamer => room_owner == Some(self.id),
            Role::Admin => true,
        }
    }
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct UserEntry {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub user: User,
    pub created_ms: i64,
    pub is_banned: bool,
}

#[derive(sqlx::FromRow)]
struct Credentials {
    #[sqlx(flatten)]
    user: User,
    password_hash: String,
    is_banned: bool,
}

#[derive(Debug)]
pub enum SignIn {
    Accepted(User),
    Banned,
    /// Wrong password.
    Wrong,
    /// No such username.
    Unknown,
}

/// Ends the broadcasts in the user's rooms.
async fn end_broadcasts_of(tx: &mut PgConnection, user: Uuid) -> Result<Vec<Ended>> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT b.id FROM broadcasts b JOIN rooms r ON r.id = b.room_id
         WHERE r.owner_id = $1 AND b.status <> 'ended' FOR UPDATE OF b",
    )
    .bind(user)
    .fetch_all(&mut *tx)
    .await?;
    Ok(end_broadcasts(tx, &ids, EndReason::Forced).await?)
}

/// Ends the broadcasts in the user's rooms and takes the user off every stage and out of every meeting.
async fn expel(tx: &mut PgConnection, user: Uuid, by: Option<&User>) -> Result<Vec<Ended>> {
    let ended = end_broadcasts_of(&mut *tx, user).await?;
    sqlx::query("UPDATE stage_members SET status = 'removed' WHERE user_id = $1 AND status IN ('requested', 'accepted')")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    take_stays(tx, user, by).await?;
    Ok(ended)
}

/// Records what was done to a user, and the broadcasts that it ended.
async fn record_removal(tx: &mut PgConnection, by: Option<&User>, action: &str, username: &str, ended: &[Ended]) -> Result<()> {
    record_by(&mut *tx, by, action, Subject::detail(json!({ "user": username }))).await?;
    record_ends(tx, by, ended).await
}

async fn record_ends(tx: &mut PgConnection, by: Option<&User>, ended: &[Ended]) -> Result<()> {
    for broadcast in ended {
        record_by(&mut *tx, by, "broadcast.end", Subject::ended(broadcast)).await?;
    }
    Ok(())
}

async fn insert_session(tx: &mut PgConnection, user: Uuid, token: &str) -> Result<()> {
    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, now() + make_interval(days => $3))")
        .bind(hash(token))
        .bind(user)
        .bind(SESSION_DAYS)
        .execute(tx)
        .await?;
    Ok(())
}

impl Store {
    pub async fn has_users(&self) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE role <> 'guest')").fetch_one(&self.pool).await?)
    }

    /// Gives nothing when the username is taken.
    pub async fn create_user(&self, username: &str, password: &str, role: Role, by: Option<&User>) -> Result<Option<Uuid>> {
        let password_hash = hash_password(password).await?;
        let mut tx = self.pool.begin().await?;
        let created = sqlx::query_scalar(
            "INSERT INTO users (id, username, password_hash, role) VALUES ($1, lower($2), $3, $4)
             ON CONFLICT (username) WHERE role <> 'guest' DO NOTHING RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(username)
        .bind(password_hash)
        .bind(role)
        .fetch_optional(&mut *tx)
        .await?;
        if created.is_some() {
            let detail = json!({ "user": username, "role": role });
            record_by(&mut tx, by, "user.create", Subject::detail(detail)).await?;
        }
        tx.commit().await?;
        Ok(created)
    }

    pub async fn users(&self) -> Result<Vec<UserEntry>> {
        let users = sqlx::query_as(
            "SELECT id, username, role, (extract(epoch FROM created_at) * 1000)::bigint AS created_ms, banned_at IS NOT NULL AS is_banned
             FROM users WHERE role <> 'guest' ORDER BY created_at, id",
        );
        Ok(users.fetch_all(&self.pool).await?)
    }

    /// Changes what is given and tells the ended broadcasts. A new password ends the user's sessions, and becoming a viewer
    /// ends the user's broadcasts. Who was an admin loses the seats in rooms that are closed to others.
    pub async fn update_user(
        &self,
        id: Uuid,
        role: Option<Role>,
        password: Option<&str>,
        by: Option<&User>,
    ) -> Result<Option<Vec<Ended>>> {
        let password_hash = match password {
            Some(password) => Some(hash_password(password).await?),
            None => None,
        };
        let mut tx = self.pool.begin().await?;
        let changed: Option<(String, Role)> = sqlx::query_as(
            "WITH old AS (SELECT id, role FROM users WHERE id = $1 AND role <> 'guest' FOR UPDATE)
             UPDATE users u SET role = COALESCE($2, u.role), password_hash = COALESCE($3, u.password_hash)
             FROM old WHERE u.id = old.id RETURNING u.username, old.role",
        )
        .bind(id)
        .bind(role)
        .bind(&password_hash)
        .fetch_optional(&mut *tx)
        .await?;
        if password_hash.is_some() {
            sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(id).execute(&mut *tx).await?;
        }
        let Some((username, old_role)) = changed else { return Ok(None) };
        let new_role = role.filter(|role| *role != old_role);
        let ended = if new_role == Some(Role::Viewer) { end_broadcasts_of(&mut tx, id).await? } else { vec![] };
        if new_role.is_some() && old_role == Role::Admin {
            take_seats(&mut tx, None, Some(id)).await?;
        }
        if new_role.is_some() || password.is_some() {
            let changes = new_role.map(|role| json!({ "role": [old_role, role] }));
            let detail = json!({ "user": username, "changes": changes, "is_password_reset": password.is_some() });
            record_by(&mut tx, by, "user.update", Subject::detail(detail)).await?;
        }
        record_ends(&mut tx, by, &ended).await?;
        self.commit_ends(tx, &ended).await?;
        self.forget_users();
        if !ended.is_empty() {
            self.after_change().await;
            self.mark_ends(&ended).await;
        }
        if new_role.is_some() {
            self.access_changed();
        }
        Ok(Some(ended))
    }

    /// Sets the user's own password and ends all sessions except the one with the token.
    pub async fn change_password(&self, user: &User, password: &str, token: &str) -> Result<()> {
        let password_hash = hash_password(password).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
            .bind(user.id)
            .bind(password_hash)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(user.id).execute(&mut *tx).await?;
        insert_session(&mut tx, user.id, token).await?;
        record(&mut tx, Some(user), "user.change_password", Subject::default()).await?;
        tx.commit().await?;
        self.forget_users();
        Ok(())
    }

    /// Deletes a user with all sessions and ends what the user is doing. Returns false when there is no such user.
    pub async fn delete_user(&self, id: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let ended = expel(&mut tx, id, by).await?;
        let username = sqlx::query_scalar("DELETE FROM users WHERE id = $1 RETURNING username");
        let username: Option<String> = username.bind(id).fetch_optional(&mut *tx).await?;
        if let Some(username) = &username {
            record_removal(&mut tx, by, "user.delete", username, &ended).await?;
        }
        self.commit_ends(tx, &ended).await?;
        self.forget_users();
        self.after_change().await;
        self.access_changed();
        self.stays_changed();
        self.mark_ends(&ended).await;
        Ok(username.is_some())
    }

    /// Keeps a user out and ends what the user is doing. Returns false when there is no such user.
    pub async fn ban_user(&self, id: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let username =
            sqlx::query_scalar("UPDATE users SET banned_at = COALESCE(banned_at, now()) WHERE id = $1 RETURNING username");
        let username: Option<String> = username.bind(id).fetch_optional(&mut *tx).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(id).execute(&mut *tx).await?;
        let ended = expel(&mut tx, id, by).await?;
        if let Some(username) = &username {
            record_removal(&mut tx, by, "user.ban", username, &ended).await?;
        }
        self.commit_ends(tx, &ended).await?;
        self.forget_users();
        self.after_change().await;
        self.access_changed();
        self.stays_changed();
        self.mark_ends(&ended).await;
        Ok(username.is_some())
    }

    /// Lets a banned user in again. Returns false when there is no such user.
    pub async fn unban_user(&self, id: Uuid, by: Option<&User>) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let username = sqlx::query_scalar("UPDATE users SET banned_at = NULL WHERE id = $1 RETURNING username");
        let username: Option<String> = username.bind(id).fetch_optional(&mut *tx).await?;
        if let Some(username) = &username {
            record_by(&mut tx, by, "user.unban", Subject::detail(json!({ "user": username }))).await?;
        }
        tx.commit().await?;
        // The invitations count again
        self.after_change().await;
        Ok(username.is_some())
    }

    /// Those of the users who exist and are not banned.
    pub(crate) async fn users_by_id(&self, ids: &[Uuid]) -> sqlx::Result<HashMap<Uuid, User>> {
        let users = sqlx::query_as("SELECT id, username, role FROM users WHERE id = ANY ($1) AND banned_at IS NULL");
        let users: Vec<User> = users.bind(ids).fetch_all(&self.pool).await?;
        Ok(users.into_iter().map(|user| (user.id, user)).collect())
    }

    pub async fn authenticate(&self, username: &str, password: &str) -> Result<SignIn> {
        let found: Option<Credentials> = sqlx::query_as(
            "SELECT id, username, role, password_hash, banned_at IS NOT NULL AS is_banned FROM users
             WHERE username = lower($1) AND role <> 'guest'",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await?;
        let Some(found) = found else {
            // Takes as long as a real check, so the time does not tell which usernames exist
            hash_password(password).await?;
            return Ok(SignIn::Unknown);
        };
        Ok(match is_password(password, found.password_hash).await? {
            false => SignIn::Wrong,
            // Only whoever knows the password learns about the ban
            true if found.is_banned => SignIn::Banned,
            true => SignIn::Accepted(found.user),
        })
    }

    /// Starts a session and forgets expired ones.
    pub async fn create_session(&self, user: Uuid, token: &str, by: Option<&User>) -> Result<()> {
        // On its own, so that it holds no locks while the new session waits for a change of the user
        sqlx::query("DELETE FROM sessions WHERE expires_at < now()").execute(&self.pool).await?;
        let mut tx = self.pool.begin().await?;
        insert_session(&mut tx, user, token).await?;
        record_by(&mut tx, by, "session.create", Subject::default()).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The user of a valid session.
    pub async fn session_user(&self, token: &str) -> Result<Option<User>> {
        let token = hash(token);
        let generation = match self.remembered_user(&token) {
            Ok(user) => return Ok(Some(user)),
            Err(generation) => generation,
        };
        let user = sqlx::query_as(
            "SELECT u.id, u.username, u.role FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now() AND u.banned_at IS NULL",
        );
        let user = user.bind(&token).fetch_optional(&self.pool).await?;
        if let Some(user) = &user {
            self.remember_user(token, user, generation);
        }
        Ok(user)
    }

    pub async fn delete_session(&self, token: &str, by: Option<&User>) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1").bind(hash(token)).execute(&mut *tx).await?;
        record_by(&mut tx, by, "session.delete", Subject::default()).await?;
        tx.commit().await?;
        self.forget_users();
        Ok(())
    }
}
