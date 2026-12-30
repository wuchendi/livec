//! Users, their passwords and sessions.

mod dto;
mod repo;
mod service;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post, put},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    app::{App, AppState},
    auth::{Admin, Token},
    error::ApiError,
    kit::credential::random_secret,
};
use dto::{Login, Me, NewUser, PasswordChange, UserChange};
pub use repo::{Role, SESSION_DAYS, SignIn, User, UserEntry};
use service::MAX_USERNAME;
pub use service::{AccountError, WeakPassword, check_password};
pub(crate) use service::{hash_password, is_password};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/session", post(sign_in).delete(sign_out))
        .route("/api/me", get(me))
        .route("/api/me/password", put(change_password))
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/users/{id}", patch(update_user).delete(delete_user))
        .route("/api/users/{id}/ban", put(ban_user).delete(unban_user))
}

async fn sign_in(State(app): AppState, Json(login): Json<Login>) -> Result<impl IntoResponse, ApiError> {
    let user = app.authenticate(&login.username, &login.password, None).await?.ok_or(ApiError::WRONG_LOGIN)?;
    let token = Token(random_secret());
    app.store.create_session(user.id, &token.0, Some(&user)).await?;
    Ok((StatusCode::CREATED, token.header(), Json(Me { user, cohost: app.has_cohost })))
}

async fn sign_out(token: Result<Token, ApiError>, State(app): AppState) -> Result<impl IntoResponse, ApiError> {
    if let Ok(Token(token)) = token {
        let user = app.store.session_user(&token).await?;
        app.store.delete_session(&token, user.as_ref()).await?;
    }
    Ok((StatusCode::NO_CONTENT, Token::expired_header()))
}

async fn me(user: User, State(app): AppState) -> Json<Me> {
    Json(Me { user, cohost: app.has_cohost })
}

/// Ends all other sessions of the user.
async fn change_password(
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

async fn list_users(_: Admin, State(app): AppState) -> Result<Json<Vec<UserEntry>>, ApiError> {
    Ok(Json(app.store.users().await?))
}

async fn create_user(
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

async fn update_user(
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

async fn delete_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    refuse_self(&admin, id)?;
    if !app.store.delete_user(id, Some(&admin)).await? {
        return Err(ApiError::NO_USER);
    }
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn ban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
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

async fn unban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if app.store.unban_user(id, Some(&admin)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}
