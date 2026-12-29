//! Who sends a request, and what they may do.

use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, RawPathParams, Request},
    http::{
        HeaderMap, HeaderName, Method,
        header::{COOKIE, HOST, ORIGIN, SET_COOKIE},
        request::Parts,
    },
    middleware::Next,
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use crate::{
    app::App,
    error::ApiError,
    modules::account::{Role, SESSION_DAYS, User},
};

/// Browsers accept this prefix only with `Secure`, `Path=/` and no domain, so no other host can set it.
const SESSION_COOKIE: &str = "__Host-livec";

/// The secret of the session that a request belongs to.
pub struct Token(pub String);

impl Token {
    fn of(headers: &HeaderMap) -> Option<Self> {
        let cookies = headers.get_all(COOKIE).iter().filter_map(|value| value.to_str().ok()).flat_map(|value| value.split(';'));
        let mut pairs = cookies.filter_map(|cookie| cookie.trim().split_once('='));
        pairs.find(|(name, _)| *name == SESSION_COOKIE).map(|(_, token)| Self(token.to_owned()))
    }

    /// Makes the browser keep the session.
    pub fn header(&self) -> [(HeaderName, String); 1] {
        cookie(&self.0, SESSION_DAYS * 86400)
    }

    pub fn expired_header() -> [(HeaderName, String); 1] {
        cookie("", 0)
    }
}

fn cookie(value: &str, seconds: i32) -> [(HeaderName, String); 1] {
    let attributes = "Path=/; HttpOnly; Secure; SameSite=Lax";
    [(SET_COOKIE, format!("{SESSION_COOKIE}={value}; Max-Age={seconds}; {attributes}"))]
}

impl<S: Sync> FromRequestParts<S> for Token {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        Self::of(&parts.headers).ok_or(ApiError::SIGNED_OUT)
    }
}

/// Refuses changes that a page of another site sends. `SameSite` alone would let through other hosts of the domain.
pub async fn refuse_other_sites(request: Request, next: Next) -> Response {
    if [Method::GET, Method::HEAD].contains(request.method()) || is_same_site(request.headers()) {
        next.run(request).await
    } else {
        ApiError::WRONG_ORIGIN.into_response()
    }
}

fn is_same_site(headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let origin = text(ORIGIN).and_then(|origin| origin.split_once("://")).map(|(_, host)| host);
    origin.is_some() && origin == text(HOST)
}

/// The signed-in user. Everything except signing in and watching needs one.
impl FromRequestParts<Arc<App>> for User {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let Token(token) = Token::from_request_parts(parts, app).await?;
        app.store.session_user(&token).await?.ok_or(ApiError::SIGNED_OUT)
    }
}

/// Nothing for guests, who may watch but not change anything.
impl axum::extract::OptionalFromRequestParts<Arc<App>> for User {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Option<Self>, ApiError> {
        let Some(Token(token)) = Token::of(&parts.headers) else { return Ok(None) };
        Ok(app.store.session_user(&token).await?)
    }
}

/// A user who may create rooms.
pub struct Streamer(pub User);

impl FromRequestParts<Arc<App>> for Streamer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        if user.role == Role::Viewer { Err(ApiError::FORBIDDEN) } else { Ok(Self(user)) }
    }
}

/// A user who may manage the room `id` in the path, which exists.
pub struct Host(pub User);

impl FromRequestParts<Arc<App>> for Host {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        let params = RawPathParams::from_request_parts(parts, app).await.map_err(|_| ApiError::NO_ROOM)?;
        let id = params.iter().find(|(name, _)| *name == "id").and_then(|(_, id)| Uuid::parse_str(id).ok());
        let room = id.and_then(|id| app.store.room(id)).ok_or(ApiError::NO_ROOM)?;
        if user.can_manage(room.owner_id) { Ok(Self(user)) } else { Err(ApiError::FORBIDDEN) }
    }
}

pub struct Admin(pub User);

impl FromRequestParts<Arc<App>> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        if user.role == Role::Admin { Ok(Self(user)) } else { Err(ApiError::FORBIDDEN) }
    }
}
