//! Users, their passwords and sessions.

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::{
    credential::hash,
    store::{Ended, Store},
};

pub const SESSION_DAYS: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Role {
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
            Role::Viewer => false,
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

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("password hashing: {0}")]
    Hash(String),
}

type Result<T> = std::result::Result<T, AccountError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WeakPassword {
    #[error("the password must have 10 to 100 characters")]
    Length,
    #[error("the password is on a list of common passwords")]
    Common,
}

/// Those with 10 or more characters among the 100,000 most used passwords of the UK's National Cyber Security Centre, in
/// lower case.
const COMMON_PASSWORDS: &str = include_str!("common-passwords.txt");

pub fn check_password(password: &str) -> std::result::Result<(), WeakPassword> {
    if !(10..=100).contains(&password.chars().count()) {
        return Err(WeakPassword::Length);
    }
    let password = password.to_lowercase();
    if COMMON_PASSWORDS.lines().any(|common| common == password) { Err(WeakPassword::Common) } else { Ok(()) }
}

/// Every password check needs 19 MB of memory, so a flood of sign-ins has to wait.
static PASSWORD_WORK: Semaphore = Semaphore::const_new(4);

async fn password_work<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    let _permit = PASSWORD_WORK.acquire().await.map_err(|e| AccountError::Hash(e.to_string()))?;
    tokio::task::spawn_blocking(work).await.map_err(|e| AccountError::Hash(e.to_string()))
}

async fn hash_password(password: &str) -> Result<String> {
    let password = password.to_owned();
    let hashed = password_work(move || Argon2::default().hash_password(password.as_bytes()).map(|h| h.to_string()));
    hashed.await?.map_err(|e| AccountError::Hash(e.to_string()))
}

async fn is_password(password: &str, stored: String) -> Result<bool> {
    let password = password.to_owned();
    password_work(move || Argon2::default().verify_password(password.as_bytes(), stored.as_str()).is_ok()).await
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
async fn end_broadcasts(tx: &mut PgConnection, user: Uuid) -> Result<Vec<Ended>> {
    let ended = sqlx::query_as(
        "UPDATE broadcasts b SET status = 'ended', ended_at = now(), end_reason = 'forced', publisher_id = NULL
         FROM rooms r WHERE r.id = b.room_id AND r.owner_id = $1 AND b.status <> 'ended'
         RETURNING b.room_id, b.end_reason AS reason, (extract(epoch FROM now() - b.live_at) * 1000)::bigint AS duration_ms",
    )
    .bind(user)
    .fetch_all(tx)
    .await?;
    Ok(ended)
}

/// Ends the broadcasts in the user's rooms and takes the user off every stage.
async fn expel(tx: &mut PgConnection, user: Uuid) -> Result<Vec<Ended>> {
    let ended = end_broadcasts(&mut *tx, user).await?;
    sqlx::query("UPDATE stage_members SET status = 'removed' WHERE user_id = $1 AND status IN ('requested', 'accepted')")
        .bind(user)
        .execute(tx)
        .await?;
    Ok(ended)
}

impl Store {
    pub async fn has_users(&self) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&self.pool).await?)
    }

    /// Gives nothing when the username is taken.
    pub async fn create_user(&self, username: &str, password: &str, role: Role) -> Result<Option<Uuid>> {
        let created = sqlx::query_scalar(
            "INSERT INTO users (id, username, password_hash, role) VALUES ($1, lower($2), $3, $4)
             ON CONFLICT (username) DO NOTHING RETURNING id",
        )
        .bind(Uuid::new_v4())
        .bind(username)
        .bind(hash_password(password).await?)
        .bind(role)
        .fetch_optional(&self.pool)
        .await?;
        Ok(created)
    }

    pub async fn users(&self) -> Result<Vec<UserEntry>> {
        let users = sqlx::query_as(
            "SELECT id, username, role, (extract(epoch FROM created_at) * 1000)::bigint AS created_ms, banned_at IS NOT NULL AS is_banned
             FROM users ORDER BY created_at, id",
        );
        Ok(users.fetch_all(&self.pool).await?)
    }

    /// Changes what is given and tells the username, the previous role and the ended broadcasts. A new password ends the
    /// user's sessions, and becoming a viewer ends the user's broadcasts.
    pub async fn update_user(
        &self,
        id: Uuid,
        role: Option<Role>,
        password: Option<&str>,
    ) -> Result<Option<(String, Role, Vec<Ended>)>> {
        let password_hash = match password {
            Some(password) => Some(hash_password(password).await?),
            None => None,
        };
        let mut tx = self.pool.begin().await?;
        let changed: Option<(String, Role)> = sqlx::query_as(
            "WITH old AS (SELECT id, role FROM users WHERE id = $1 FOR UPDATE)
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
        let is_demoted = role == Some(Role::Viewer) && changed.as_ref().is_some_and(|(_, old)| *old != Role::Viewer);
        let ended = if is_demoted { end_broadcasts(&mut tx, id).await? } else { vec![] };
        tx.commit().await?;
        self.forget_users();
        if !ended.is_empty() {
            self.after_change().await;
            self.mark_ends(&ended).await;
        }
        Ok(changed.map(|(username, old_role)| (username, old_role, ended)))
    }

    /// Deletes a user with all sessions, ends what the user is doing, and tells the username and the ended broadcasts.
    pub async fn delete_user(&self, id: Uuid) -> Result<Option<(String, Vec<Ended>)>> {
        let mut tx = self.pool.begin().await?;
        let ended = expel(&mut tx, id).await?;
        let username = sqlx::query_scalar("DELETE FROM users WHERE id = $1 RETURNING username");
        let username: Option<String> = username.bind(id).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        self.forget_users();
        self.after_change().await;
        self.mark_ends(&ended).await;
        Ok(username.map(|username| (username, ended)))
    }

    /// Keeps a user out, ends what the user is doing, and tells the username and the ended broadcasts.
    pub async fn ban_user(&self, id: Uuid) -> Result<Option<(String, Vec<Ended>)>> {
        let mut tx = self.pool.begin().await?;
        let username =
            sqlx::query_scalar("UPDATE users SET banned_at = COALESCE(banned_at, now()) WHERE id = $1 RETURNING username");
        let username: Option<String> = username.bind(id).fetch_optional(&mut *tx).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(id).execute(&mut *tx).await?;
        let ended = expel(&mut tx, id).await?;
        tx.commit().await?;
        self.forget_users();
        self.after_change().await;
        self.mark_ends(&ended).await;
        Ok(username.map(|username| (username, ended)))
    }

    /// Lets a banned user in again and tells the username.
    pub async fn unban_user(&self, id: Uuid) -> Result<Option<String>> {
        let username = sqlx::query_scalar("UPDATE users SET banned_at = NULL WHERE id = $1 RETURNING username");
        Ok(username.bind(id).fetch_optional(&self.pool).await?)
    }

    pub async fn authenticate(&self, username: &str, password: &str) -> Result<SignIn> {
        let found: Option<Credentials> = sqlx::query_as(
            "SELECT id, username, role, password_hash, banned_at IS NOT NULL AS is_banned FROM users WHERE username = lower($1)",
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
    pub async fn create_session(&self, user: Uuid, token: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE expires_at < now()").execute(&self.pool).await?;
        sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, now() + make_interval(days => $3))")
            .bind(hash(token))
            .bind(user)
            .bind(SESSION_DAYS)
            .execute(&self.pool)
            .await?;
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

    pub async fn delete_session(&self, token: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1").bind(hash(token)).execute(&self.pool).await?;
        self.forget_users();
        Ok(())
    }
}
