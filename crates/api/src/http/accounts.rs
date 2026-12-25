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
    credential::random_secret,
    store::{AUDIT_PAGE, Subject},
};

const MAX_USERNAME: usize = 32;

impl App {
    /// Gives nothing for a wrong password; too many wrong ones block the username for a while, whether it exists or not.
    async fn authenticate(&self, username: &str, password: &str) -> Result<Option<User>, ApiError> {
        let username = username.trim().to_lowercase();
        if username.chars().count() > MAX_USERNAME {
            return Ok(None);
        }
        // Counting before the check also stops many attempts at once
        if !self.sign_in_limit.allow(username.clone()) {
            return Err(ApiError::too_many("too_many_passwords"));
        }
        let result = match self.store.authenticate(&username, password).await? {
            SignIn::Wrong => return Ok(None),
            SignIn::Banned => Err(ApiError::BANNED),
            SignIn::Accepted(user) => Ok(Some(user)),
        };
        self.sign_in_limit.forget(&username);
        result
    }
}

#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
}

pub async fn sign_in(State(app): AppState, Json(login): Json<Login>) -> Result<impl IntoResponse, ApiError> {
    let user = app.authenticate(&login.username, &login.password).await?.ok_or(ApiError::WRONG_LOGIN)?;
    let token = Token(random_secret());
    app.store.create_session(user.id, &token.0).await?;
    app.audit(&user, "session.create", Subject::default()).await;
    Ok((StatusCode::CREATED, token.header(), Json(user)))
}

pub async fn sign_out(token: Result<Token, ApiError>, State(app): AppState) -> Result<impl IntoResponse, ApiError> {
    if let Ok(Token(token)) = token {
        app.store.delete_session(&token).await?;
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
    if app.authenticate(&user.username, &change.current).await?.is_none() {
        return Err(ApiError::invalid("wrong_password"));
    }
    app.store.update_user(user.id, None, Some(&change.new)).await?;
    app.store.create_session(user.id, &token).await?;
    app.audit(&user, "user.change_password", Subject::default()).await;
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
    let id = app.store.create_user(&username, &new.password, new.role).await?;
    let id = id.ok_or(ApiError::conflict("username_taken"))?;
    app.audit(&admin, "user.create", Subject::detail(json!({ "user": username, "role": new.role }))).await;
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
    let username = app.store.update_user(id, change.role, password).await?.ok_or(ApiError::NO_USER)?;
    let detail = json!({ "user": username, "role": change.role, "is_password_reset": password.is_some() });
    app.audit(&admin, "user.update", Subject::detail(detail)).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    refuse_self(&admin, id)?;
    let username = app.store.delete_user(id).await?.ok_or(ApiError::NO_USER)?;
    app.wake.notify_one();
    app.audit(&admin, "user.delete", Subject::detail(json!({ "user": username }))).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn ban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    refuse_self(&admin, id)?;
    let username = app.store.ban_user(id).await?.ok_or(ApiError::NO_USER)?;
    app.wake.notify_one();
    app.audit(&admin, "user.ban", Subject::detail(json!({ "user": username }))).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Keeps at least one admin.
fn refuse_self(admin: &User, id: Uuid) -> Result<(), ApiError> {
    if id == admin.id { Err(ApiError::conflict("own_account")) } else { Ok(()) }
}

pub async fn unban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let username = app.store.unban_user(id).await?.ok_or(ApiError::NO_USER)?;
    app.audit(&admin, "user.unban", Subject::detail(json!({ "user": username }))).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Page {
    #[serde(default)]
    page: u32,
}

pub async fn audit_log(_: Admin, State(app): AppState, Query(Page { page }): Query<Page>) -> Result<Json<Value>, ApiError> {
    let (items, total) = app.store.audit_log(page).await?;
    Ok(Json(json!({ "items": items, "total": total, "page_size": AUDIT_PAGE })))
}
