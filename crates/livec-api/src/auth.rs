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
    modules::{
        account::{Role, SESSION_DAYS, User},
        room::{Holder, Room},
    },
};

/// Browsers accept this prefix only with `Secure`, `Path=/` and no domain, so no other host can set it.
const SESSION_COOKIE: &str = "__Host-livec";
const PASS_DAYS: i32 = 30;

/// The secret of the session that a request belongs to.
pub struct Token(pub String);

impl Token {
    fn of(headers: &HeaderMap) -> Option<Self> {
        cookie_value(headers, SESSION_COOKIE).map(|token| Self(token.to_owned()))
    }

    /// Makes the browser keep the session.
    pub fn header(&self) -> [(HeaderName, String); 1] {
        cookie(SESSION_COOKIE, &self.0, SESSION_DAYS)
    }

    pub fn expired_header() -> [(HeaderName, String); 1] {
        cookie(SESSION_COOKIE, "", 0)
    }
}

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let cookies = headers.get_all(COOKIE).iter().filter_map(|value| value.to_str().ok()).flat_map(|value| value.split(';'));
    let mut pairs = cookies.filter_map(|cookie| cookie.trim().split_once('='));
    pairs.find(|(other, _)| *other == name).map(|(_, value)| value)
}

fn cookie(name: &str, value: &str, days: i32) -> [(HeaderName, String); 1] {
    let attributes = "Path=/; HttpOnly; Secure; SameSite=Lax";
    [(SET_COOKIE, format!("{name}={value}; Max-Age={}; {attributes}", days * 86400))]
}

fn pass_cookie(room: Uuid) -> String {
    format!("{SESSION_COOKIE}-{room}")
}

/// Makes the browser keep the proof that somebody knew the password of the room.
pub fn pass_header(room: Uuid, pass: &str) -> [(HeaderName, String); 1] {
    cookie(&pass_cookie(room), pass, PASS_DAYS)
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

/// The room `id` in the path.
async fn room_in_path(parts: &mut Parts, app: &Arc<App>) -> Result<Room, ApiError> {
    let params = RawPathParams::from_request_parts(parts, app).await.map_err(|_| ApiError::NO_ROOM)?;
    let id = params.iter().find(|(name, _)| *name == "id").and_then(|(_, id)| Uuid::parse_str(id).ok());
    id.and_then(|id| app.store.room(id)).ok_or(ApiError::NO_ROOM)
}

/// What the user and the cookies of a request give to enter the room with.
pub fn holder(app: &App, headers: &HeaderMap, room: &Room, user: Option<&User>) -> Holder {
    let pass = cookie_value(headers, &pass_cookie(room.id));
    let has_pass = pass.zip(room.password_hash.as_ref()).is_some_and(|(pass, hash)| app.signer.verify_pass(room.id, hash, pass));
    Holder { user: user.map(|user| user.id), entry: room.entry().filter(|_| has_pass) }
}

/// Somebody who may enter the room `id` in the path, which exists.
pub struct Visitor {
    pub room: Room,
    pub user: Option<User>,
    pub holder: Holder,
}

impl Visitor {
    /// Applies the rule of the room to the session and the pass in the cookies.
    pub async fn of(app: &App, headers: &HeaderMap, room: Room) -> Result<Self, ApiError> {
        let user = match Token::of(headers) {
            Some(Token(token)) => app.store.session_user(&token).await?,
            None => None,
        };
        let holder = holder(app, headers, &room, user.as_ref());
        room.admit(&holder, user.as_ref())?;
        Ok(Self { room, user, holder })
    }
}

impl FromRequestParts<Arc<App>> for Visitor {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let room = room_in_path(parts, app).await?;
        Self::of(app, &parts.headers, room).await
    }
}

/// A user who may manage the room `id` in the path, which exists.
pub struct Host(pub User);

impl FromRequestParts<Arc<App>> for Host {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        let room = room_in_path(parts, app).await?;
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
