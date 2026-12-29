//! Signing in, users and the audit log.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    App, AppState,
    auth::{Admin, Token},
    error::ApiError,
};
use crate::{
    accounts::{Role, SignIn, User, UserEntry, check_password},
    client::Client,
    credential::random_secret,
    store::{AUDIT_PAGE, Subject},
};

const MAX_USERNAME: usize = 32;

impl App {
    /// Gives nothing for a wrong password; too many wrong ones pause the network of the client for a while. `signed_in` is
    /// the user who confirms the own password.
    async fn authenticate(&self, username: &str, password: &str, signed_in: Option<&User>) -> Result<Option<User>, ApiError> {
        let username = username.trim().to_lowercase();
        if username.chars().count() > MAX_USERNAME {
            return Ok(None);
        }
        let refuse = async |detail| {
            let action = if signed_in.is_some() { "user.refuse_password" } else { "session.refuse" };
            self.store.audit(signed_in, action, Subject::detail(detail)).await;
        };
        let network = Client::current().network();
        // Counting before the check also stops many attempts at once
        if !self.sign_in_limit.allow(network) {
            if self.sign_in_notice.allow(network) {
                refuse(json!({ "reason": "too_many_passwords" })).await;
            }
            return Err(ApiError::too_many("too_many_passwords"));
        }
        match self.store.authenticate(&username, password).await? {
            SignIn::Accepted(user) => {
                self.sign_in_limit.take_back(&network);
                Ok(Some(user))
            }
            SignIn::Banned => {
                refuse(json!({ "reason": "banned", "user": username })).await;
                Err(ApiError::BANNED)
            }
            SignIn::Wrong => {
                refuse(json!({ "reason": "wrong_password", "user": username })).await;
                Ok(None)
            }
            // Without the name, because it may be a password in the wrong field
            SignIn::Unknown => {
                refuse(json!({ "reason": "unknown_user" })).await;
                Ok(None)
            }
        }
    }
}

#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
}

pub async fn sign_in(State(app): AppState, Json(login): Json<Login>) -> Result<impl IntoResponse, ApiError> {
    let user = app.authenticate(&login.username, &login.password, None).await?.ok_or(ApiError::WRONG_LOGIN)?;
    let token = Token(random_secret());
    app.store.create_session(user.id, &token.0, Some(&user)).await?;
    Ok((StatusCode::CREATED, token.header(), Json(user)))
}

pub async fn sign_out(token: Result<Token, ApiError>, State(app): AppState) -> Result<impl IntoResponse, ApiError> {
    if let Ok(Token(token)) = token {
        let user = app.store.session_user(&token).await?;
        app.store.delete_session(&token, user.as_ref()).await?;
    }
    Ok((StatusCode::NO_CONTENT, Token::expired_header()))
}

pub async fn me(user: User) -> Json<User> {
    Json(user)
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current: String,
    new: String,
}

/// Ends all other sessions of the user.
pub async fn change_password(
    user: User,
    Token(token): Token,
    State(app): AppState,
    Json(change): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    check_password(&change.new)?;
    if app.authenticate(&user.username, &change.current, Some(&user)).await?.is_none() {
        return Err(ApiError::invalid("wrong_password"));
    }
    app.store.change_password(&user, &change.new, &token).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_users(_: Admin, State(app): AppState) -> Result<Json<Vec<UserEntry>>, ApiError> {
    Ok(Json(app.store.users().await?))
}

#[derive(Deserialize)]
pub struct NewUser {
    username: String,
    password: String,
    role: Role,
}

pub async fn create_user(
    Admin(admin): Admin,
    State(app): AppState,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let username = new.username.trim().to_lowercase();
    let is_valid = |c: char| c.is_alphanumeric() || "._-".contains(c);
    if !(1..=MAX_USERNAME).contains(&username.chars().count()) || !username.chars().all(is_valid) {
        return Err(ApiError::invalid("invalid_username"));
    }
    check_password(&new.password)?;
    let id = app.store.create_user(&username, &new.password, new.role, Some(&admin)).await?;
    let id = id.ok_or(ApiError::conflict("username_taken"))?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[derive(Deserialize)]
pub struct UserChange {
    role: Option<Role>,
    password: Option<String>,
}

pub async fn update_user(
    Admin(admin): Admin,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<UserChange>,
) -> Result<StatusCode, ApiError> {
    if change.role.is_some_and(|role| role != Role::Admin) {
        refuse_self(&admin, id)?;
    }
    let password = change.password.as_deref();
    password.map(check_password).transpose()?;
    let ended = app.store.update_user(id, change.role, password, Some(&admin)).await?.ok_or(ApiError::NO_USER)?;
    if !ended.is_empty() {
        app.wake.notify_one();
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    refuse_self(&admin, id)?;
    if !app.store.delete_user(id, Some(&admin)).await? {
        return Err(ApiError::NO_USER);
    }
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

pub async fn ban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    refuse_self(&admin, id)?;
    if !app.store.ban_user(id, Some(&admin)).await? {
        return Err(ApiError::NO_USER);
    }
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// Keeps at least one admin.
fn refuse_self(admin: &User, id: Uuid) -> Result<(), ApiError> {
    if id == admin.id { Err(ApiError::conflict("own_account")) } else { Ok(()) }
}

pub async fn unban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if app.store.unban_user(id, Some(&admin)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}

#[derive(Deserialize)]
pub struct AuditQuery {
    #[serde(default)]
    page: u32,
    kind: Option<String>,
    search: Option<String>,
}

pub async fn audit_log(_: Admin, State(app): AppState, Query(query): Query<AuditQuery>) -> Result<Json<Value>, ApiError> {
    let (items, total) = app.store.audit_log(query.page, query.kind.as_deref(), query.search.as_deref()).await?;
    Ok(Json(json!({ "items": items, "total": total, "page_size": AUDIT_PAGE })))
}
