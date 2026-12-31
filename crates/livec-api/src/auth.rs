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
use serde_json::json;
use uuid::Uuid;

use crate::{
    app::App,
    error::ApiError,
    kit::client::Client,
    modules::{
        account::{Role, SESSION_DAYS, User, hash_password, is_password},
        audit::Subject,
        meeting::Session,
        room::{Holder, Room},
    },
};

/// Browsers accept this prefix only with `Secure`, `Path=/` and no domain, so no other host can set it.
const SESSION_COOKIE: &str = "__Host-livec";
const PASS_DAYS: i32 = 30;
/// Guests are deleted earlier when they do not come back.
const GUEST_DAYS: i32 = 30;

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

fn pass_cookie(id: Uuid) -> String {
    format!("{SESSION_COOKIE}-{id}")
}

fn guest_cookie(meeting: Uuid) -> String {
    format!("{SESSION_COOKIE}-guest-{meeting}")
}

/// Makes the browser keep the secret of a guest, which only the requests of this meeting accept.
pub fn guest_header(meeting: Uuid, token: &str) -> [(HeaderName, String); 1] {
    cookie(&guest_cookie(meeting), token, GUEST_DAYS)
}

/// What can have a password of its own.
#[derive(Clone, Copy)]
pub enum Place {
    Room(Uuid),
    Meeting(Uuid),
}

/// Hashes a new password of a room or meeting, or refuses it with the code.
pub async fn hash_entry_password(password: Option<&str>, invalid: &'static str) -> Result<Option<String>, ApiError> {
    match password {
        Some(password) if !(4..=64).contains(&password.chars().count()) => Err(ApiError::invalid(invalid)),
        Some(password) => Ok(Some(hash_password(password).await?)),
        None => Ok(None),
    }
}

impl App {
    /// Gives a cookie with a pass for the right password, which proves later that somebody knew it. Too many wrong ones
    /// pause the network of the client for a while.
    pub async fn enter(
        &self,
        place: Place,
        password_hash: Option<&str>,
        password: &str,
        user: Option<&User>,
    ) -> Result<[(HeaderName, String); 1], ApiError> {
        let (id, action, none, wrong) = match place {
            Place::Room(id) => (id, "room.refuse_password", "no_room_password", "wrong_room_password"),
            Place::Meeting(id) => (id, "meeting.refuse_password", "no_meeting_password", "wrong_meeting_password"),
        };
        let Some(password_hash) = password_hash else { return Err(ApiError::conflict(none)) };
        let refuse = async |reason| {
            let subject = match place {
                Place::Room(id) => Subject::room(id),
                Place::Meeting(id) => Subject::meeting(id),
            };
            self.store.audit(user, action, subject.with(json!({ "reason": reason }))).await;
        };
        let network = Client::current().network();
        // Counting before the check also stops many attempts at once
        if !self.entry_limit.allow(network) {
            if self.entry_notice.allow(network) {
                refuse("too_many_passwords").await;
            }
            return Err(ApiError::too_many("too_many_passwords"));
        }
        if !is_password(password, password_hash.to_owned()).await? {
            refuse("wrong_password").await;
            return Err(ApiError::invalid(wrong));
        }
        self.entry_limit.take_back(&network);
        Ok(cookie(&pass_cookie(id), &self.signer.pass(id, password_hash), PASS_DAYS))
    }

    /// The cookies have a pass for this room or meeting and its current password.
    pub fn has_pass(&self, headers: &HeaderMap, id: Uuid, password_hash: &str) -> bool {
        cookie_value(headers, &pass_cookie(id)).is_some_and(|pass| self.signer.verify_pass(id, password_hash, pass))
    }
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

async fn signed_in(app: &App, headers: &HeaderMap) -> Result<Option<User>, ApiError> {
    let Some(Token(token)) = Token::of(headers) else { return Ok(None) };
    Ok(app.store.session_user(&token).await?)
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
        signed_in(app, &parts.headers).await
    }
}

/// A user who may create rooms.
pub struct Streamer(pub User);

impl FromRequestParts<Arc<App>> for Streamer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        if matches!(user.role, Role::Guest | Role::Viewer) { Err(ApiError::FORBIDDEN) } else { Ok(Self(user)) }
    }
}

async fn id_in_path(parts: &mut Parts, app: &Arc<App>) -> Option<Uuid> {
    let params = RawPathParams::from_request_parts(parts, app).await.ok()?;
    params.iter().find(|(name, _)| *name == "id").and_then(|(_, id)| Uuid::parse_str(id).ok())
}

/// The room `id` in the path.
async fn room_in_path(parts: &mut Parts, app: &Arc<App>) -> Result<Room, ApiError> {
    id_in_path(parts, app).await.and_then(|id| app.store.room(id)).ok_or(ApiError::NO_ROOM)
}

/// What the user and the cookies of a request give to enter the room with.
pub fn holder(app: &App, headers: &HeaderMap, room: &Room, user: Option<&User>) -> Holder {
    let has_pass = room.password_hash.as_ref().is_some_and(|hash| app.has_pass(headers, room.id, hash));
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
        let user = signed_in(app, headers).await?;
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

/// The signed-in user, or a guest of the meeting `id` in the path. Only what a guest may do takes this instead of `User`.
pub struct Participant(pub User);

impl Participant {
    async fn find(parts: &mut Parts, app: &Arc<App>) -> Result<Option<Self>, ApiError> {
        if let Some(user) = signed_in(app, &parts.headers).await? {
            return Ok(Some(Self(user)));
        }
        let Some(meeting) = id_in_path(parts, app).await else { return Ok(None) };
        let Some(token) = cookie_value(&parts.headers, &guest_cookie(meeting)) else { return Ok(None) };
        Ok(app.store.guest(meeting, token).await?.map(Self))
    }
}

impl FromRequestParts<Arc<App>> for Participant {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        Self::find(parts, app).await?.ok_or(ApiError::SIGNED_OUT)
    }
}

/// Nobody for whoever has only the link.
impl axum::extract::OptionalFromRequestParts<Arc<App>> for Participant {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Option<Self>, ApiError> {
        Self::find(parts, app).await
    }
}

/// Somebody who is in the session of the meeting `id` in the path.
pub struct Attendee {
    pub user: User,
    pub meeting: Uuid,
    pub session: Session,
}

impl FromRequestParts<Arc<App>> for Attendee {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let Participant(user) = Participant::find(parts, app).await?.ok_or(ApiError::SIGNED_OUT)?;
        let meeting = id_in_path(parts, app).await.ok_or(ApiError::NO_MEETING)?;
        let session = app.store.meeting_session(meeting, &user).await?;
        Ok(Self { user, meeting, session })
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
