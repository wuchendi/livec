//! Public API and the internal callback endpoints for SRS and LiveKit.

mod chat;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{FromRequestParts, Path, Query, RawPathParams, Request, State},
    http::{HeaderMap, Method, StatusCode, header::AUTHORIZATION, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};
use livekit_api::{access_token::TokenVerifier, webhooks::WebhookReceiver};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tracing::Instrument;
use uuid::Uuid;

use crate::{
    accounts::{AccountError, Role, SignIn, User, UserEntry},
    chat::Chat,
    credential::{PlaybackSigner, hash, random_secret, unix_now},
    limits::RateLimiter,
    stage::{HOST, LiveKit, StageError},
    store::{Accepted, Changed, Member, PublishCredential, Room, Store, Subject},
};

const MAX_USERNAME: usize = 32;
const PLAYBACK_SECONDS: u64 = 300;
/// Long enough to watch a whole show with breaks.
const REPLAY_SECONDS: u64 = 12 * 3600;

pub struct App {
    pub store: Store,
    pub signer: PlaybackSigner,
    pub stage: LiveKit,
    /// Address of the stage server for browsers.
    pub stage_url: String,
    pub stage_verifier: TokenVerifier,
    pub hook_secret_hash: Vec<u8>,
    pub wake: Arc<Notify>,
    pub chat: Chat,
    /// Messages by user.
    pub message_limit: RateLimiter<Uuid>,
    /// Wrong passwords by username.
    pub sign_in_limit: RateLimiter<String>,
}

pub fn message_limit() -> RateLimiter<Uuid> {
    RateLimiter::new(5, Duration::from_secs(10))
}

pub fn sign_in_limit() -> RateLimiter<String> {
    RateLimiter::new(10, Duration::from_secs(300))
}

impl App {
    /// Gives nothing for a wrong password; too many wrong ones block the username for a while, whether it exists or not.
    async fn authenticate(&self, username: &str, password: &str) -> Result<Option<User>, ApiError> {
        let username = username.trim().to_lowercase();
        if username.chars().count() > MAX_USERNAME {
            return Ok(None);
        }
        // Counting before the check also stops many attempts at once
        if !self.sign_in_limit.allow(username.clone()) {
            return Err(ApiError::TooMany("too many wrong passwords, try again in 5 minutes"));
        }
        let result = match self.store.authenticate(&username, password).await? {
            SignIn::Wrong => return Ok(None),
            SignIn::Banned => Err(ApiError::Banned),
            SignIn::Accepted(user) => Ok(Some(user)),
        };
        self.sign_in_limit.forget(&username);
        result
    }

    /// Records what a user did. The change already happened, so a failure here is only logged.
    async fn audit(&self, user: &User, action: &str, subject: Subject) {
        let actor = &user.username;
        tracing::info!(actor, action, room = subject.room.map(tracing::field::display), "audit");
        if let Err(error) = self.store.add_audit_entry(actor, action, subject).await {
            tracing::error!(%error, action, "audit entry not saved");
        }
    }
}

type AppState = State<Arc<App>>;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("sign in first")]
    Unauthorized,
    #[error("wrong username or password")]
    WrongLogin,
    #[error("not allowed")]
    Forbidden,
    #[error("this account is banned")]
    Banned,
    #[error("room not found")]
    NotFound,
    #[error("user not found")]
    NoUser,
    #[error("{0}")]
    Conflict(&'static str),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    TooMany(&'static str),
    #[error("internal error")]
    Database(#[from] sqlx::Error),
    #[error("internal error")]
    Account(#[from] AccountError),
    #[error("the stage server is not available")]
    Stage(#[from] StageError),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::Unauthorized | Self::WrongLogin => StatusCode::UNAUTHORIZED,
            Self::Forbidden | Self::Banned => StatusCode::FORBIDDEN,
            Self::NotFound | Self::NoUser => StatusCode::NOT_FOUND,
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::TooMany(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::Database(error) => {
                tracing::error!(%error, "database request failed");
                StatusCode::INTERNAL_SERVER_ERROR
            }
            Self::Account(error) => {
                tracing::error!(%error, "account request failed");
                StatusCode::INTERNAL_SERVER_ERROR
            }
            Self::Stage(error) => {
                tracing::warn!(%error, "stage request failed");
                StatusCode::BAD_GATEWAY
            }
        };
        (status, Json(json!({ "error": self.to_string() }))).into_response()
    }
}

/// The signed-in user. Everything except signing in needs one; guests on stage use the secret of their seat.
impl FromRequestParts<Arc<App>> for User {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let token = bearer(&parts.headers).ok_or(ApiError::Unauthorized)?;
        app.store.session_user(token).await?.ok_or(ApiError::Unauthorized)
    }
}

/// A user who may create rooms.
struct Streamer(User);

impl FromRequestParts<Arc<App>> for Streamer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        if user.role == Role::Viewer { Err(ApiError::Forbidden) } else { Ok(Self(user)) }
    }
}

/// A user who may manage the room `id` in the path.
struct Host(User);

impl FromRequestParts<Arc<App>> for Host {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let Streamer(user) = Streamer::from_request_parts(parts, app).await?;
        let params = RawPathParams::from_request_parts(parts, app).await.map_err(|_| ApiError::NotFound)?;
        let id = params.iter().find(|(name, _)| *name == "id").and_then(|(_, id)| Uuid::parse_str(id).ok());
        let room = id.ok_or(ApiError::NotFound)?;
        if user.role == Role::Admin || app.store.owns_room(user.id, room).await? {
            Ok(Self(user))
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

struct Admin(User);

impl FromRequestParts<Arc<App>> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let user = User::from_request_parts(parts, app).await?;
        if user.role == Role::Admin { Ok(Self(user)) } else { Err(ApiError::Forbidden) }
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

/// A guest, identified by the request id in the path and its secret.
struct Guest(Member);

impl FromRequestParts<Arc<App>> for Guest {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let Path(id) = Path::<Uuid>::from_request_parts(parts, app).await.map_err(|_| ApiError::NotFound)?;
        let secret = bearer(&parts.headers).ok_or(ApiError::NotFound)?;
        app.store.member(id, secret).await?.map(Self).ok_or(ApiError::NotFound)
    }
}

pub fn public_router(app: Arc<App>) -> Router {
    Router::new()
        .route("/livez", get(|| async { "ok" }))
        .route("/api/session", post(sign_in).delete(sign_out))
        .route("/api/me", get(async |user: User| Json(user)))
        .route("/api/me/password", put(change_password))
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/users/{id}", patch(update_user).delete(delete_user))
        .route("/api/users/{id}/ban", put(ban_user).delete(unban_user))
        .route("/api/audit", get(audit_log))
        .route("/api/rooms", get(list_rooms).post(create_room))
        .route("/api/rooms/{id}", get(get_room).patch(update_room).delete(delete_room))
        .route("/api/rooms/{id}/recordings", get(list_recordings))
        .route("/api/rooms/{id}/stream-key", post(reset_stream_key))
        .route("/api/rooms/{id}/broadcast", post(create_broadcast).delete(end_broadcast))
        .route("/api/rooms/{id}/whip", post(issue_whip))
        .route("/api/rooms/{id}/stage", get(list_members).post(join_as_host))
        .route("/api/rooms/{id}/stage/requests", post(request_seat))
        .route("/api/rooms/{id}/stage/members/{member}", delete(dismiss_member))
        .route("/api/rooms/{id}/stage/members/{member}/accept", post(accept_member))
        .route("/api/rooms/{id}/stage/members/{member}/mute", post(mute_member))
        .route("/api/rooms/{id}/messages", get(chat::follow).post(chat::post_message))
        .route("/api/rooms/{id}/messages/{message}", delete(chat::delete_message))
        .route("/api/rooms/{id}/mutes", get(chat::list_muted))
        .route("/api/rooms/{id}/mutes/{user}", put(chat::mute).delete(chat::unmute))
        .route("/api/seats/{id}", get(seat).delete(leave_stage))
        .with_state(app)
        .layer(middleware::from_fn(log_request))
}

/// Writes one line per request. Successful reads are mostly polls and only show at debug level.
async fn log_request(request: Request, next: Next) -> Response {
    let (method, path, start) = (request.method().clone(), request.uri().path().to_owned(), Instant::now());
    // The span adds the id to every line that the request causes
    let span = tracing::error_span!("request", id = %Uuid::new_v4());
    async move {
        let response = next.run(request).await;
        let (status, ms) = (response.status(), start.elapsed().as_millis().try_into().unwrap_or(u64::MAX));
        if method == Method::GET && status.is_success() {
            tracing::debug!(%method, path, status = status.as_u16(), ms, "request");
        } else {
            tracing::info!(%method, path, status = status.as_u16(), ms, "request");
        }
        response
    }
    .instrument(span)
    .await
}

pub fn internal_router(app: Arc<App>) -> Router {
    Router::new()
        .route("/hooks/srs", post(srs_hook))
        .route("/hooks/livekit", post(livekit_hook))
        .route("/authorize/replay", get(authorize_replay))
        .with_state(app)
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
}

async fn sign_in(State(app): AppState, Json(login): Json<Login>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let user = app.authenticate(&login.username, &login.password).await?.ok_or(ApiError::WrongLogin)?;
    let token = random_secret();
    app.store.create_session(user.id, &token).await?;
    app.audit(&user, "session.create", Subject::default()).await;
    Ok((StatusCode::CREATED, Json(json!({ "token": token }))))
}

async fn sign_out(_: User, State(app): AppState, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    app.store.delete_session(bearer(&headers).ok_or(ApiError::Unauthorized)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PasswordChange {
    current: String,
    new: String,
}

/// Ends all other sessions of the user.
async fn change_password(
    user: User,
    State(app): AppState,
    headers: HeaderMap,
    Json(change): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    let new = valid_password(&change.new)?;
    if app.authenticate(&user.username, &change.current).await?.is_none() {
        return Err(ApiError::Invalid("the current password is wrong"));
    }
    app.store.update_user(user.id, None, Some(new)).await?;
    app.store.create_session(user.id, bearer(&headers).ok_or(ApiError::Unauthorized)?).await?;
    app.audit(&user, "user.change_password", Subject::default()).await;
    Ok(StatusCode::NO_CONTENT)
}

fn valid_password(password: &str) -> Result<&str, ApiError> {
    if !(8..=100).contains(&password.chars().count()) {
        return Err(ApiError::Invalid("the password must have 8 to 100 characters"));
    }
    Ok(password)
}

async fn list_users(_: Admin, State(app): AppState) -> Result<Json<Vec<UserEntry>>, ApiError> {
    Ok(Json(app.store.users().await?))
}

#[derive(Deserialize)]
struct NewUser {
    username: String,
    password: String,
    role: Role,
}

async fn create_user(
    Admin(admin): Admin,
    State(app): AppState,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let username = new.username.trim().to_lowercase();
    let is_valid = |c: char| c.is_alphanumeric() || "._-".contains(c);
    if !(1..=MAX_USERNAME).contains(&username.chars().count()) || !username.chars().all(is_valid) {
        return Err(ApiError::Invalid("the username must have 1 to 32 letters, digits or ._-"));
    }
    let id = app.store.create_user(&username, valid_password(&new.password)?, new.role).await?;
    let id = id.ok_or(ApiError::Conflict("the username is taken"))?;
    let detail = json!({ "user": username, "role": new.role });
    app.audit(&admin, "user.create", Subject { detail: Some(detail), ..Subject::default() }).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[derive(Deserialize)]
struct UserChange {
    role: Option<Role>,
    password: Option<String>,
}

async fn update_user(
    Admin(admin): Admin,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<UserChange>,
) -> Result<StatusCode, ApiError> {
    // Keeps at least one admin
    if id == admin.id && change.role.is_some_and(|role| role != Role::Admin) {
        return Err(ApiError::Conflict("you cannot change your own role"));
    }
    let password = change.password.as_deref().map(valid_password).transpose()?;
    let username = app.store.update_user(id, change.role, password).await?.ok_or(ApiError::NoUser)?;
    let detail = json!({ "user": username, "role": change.role, "is_password_reset": password.is_some() });
    app.audit(&admin, "user.update", Subject { detail: Some(detail), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if id == admin.id {
        return Err(ApiError::Conflict("you cannot delete yourself"));
    }
    let username = app.store.delete_user(id).await?.ok_or(ApiError::NoUser)?;
    app.wake.notify_one();
    app.audit(&admin, "user.delete", Subject { detail: Some(json!({ "user": username })), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn ban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if id == admin.id {
        return Err(ApiError::Conflict("you cannot ban yourself"));
    }
    let username = app.store.ban_user(id).await?.ok_or(ApiError::NoUser)?;
    app.wake.notify_one();
    app.audit(&admin, "user.ban", Subject { detail: Some(json!({ "user": username })), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn unban_user(Admin(admin): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let username = app.store.unban_user(id).await?.ok_or(ApiError::NoUser)?;
    app.audit(&admin, "user.unban", Subject { detail: Some(json!({ "user": username })), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    page: u32,
}

async fn audit_log(_: Admin, State(app): AppState, Query(Page { page }): Query<Page>) -> Result<Json<Value>, ApiError> {
    let (items, total) = app.store.audit_log(page).await?;
    Ok(Json(json!({ "items": items, "total": total })))
}

#[derive(Serialize)]
struct RoomSummary {
    id: Uuid,
    name: String,
    mode: String,
    status: Option<String>,
    end_reason: Option<String>,
    live_ms: Option<i64>,
    can_manage: bool,
    /// Username, for those who manage the room.
    owner: Option<String>,
}

impl RoomSummary {
    fn new(room: Room, user: &User) -> Self {
        let can_manage = user.can_manage(room.owner_id);
        Self {
            id: room.id,
            name: room.name,
            mode: room.mode,
            status: room.status,
            end_reason: room.end_reason,
            live_ms: room.live_ms,
            can_manage,
            owner: room.owner.filter(|_| can_manage),
        }
    }
}

async fn list_rooms(user: User, State(app): AppState) -> Result<Json<Vec<RoomSummary>>, ApiError> {
    Ok(Json(app.store.rooms().await?.into_iter().map(|room| RoomSummary::new(room, &user)).collect()))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Standard,
    Cohost,
}

impl Mode {
    fn name(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Cohost => "cohost",
        }
    }
}

#[derive(Deserialize)]
struct NewRoom {
    name: String,
    #[serde(default = "standard")]
    mode: Mode,
}

fn standard() -> Mode {
    Mode::Standard
}

async fn create_room(
    Streamer(user): Streamer,
    State(app): AppState,
    Json(room): Json<NewRoom>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (name, mode, key) = (valid_name(&room.name)?, room.mode.name(), random_secret());
    let id = app.store.create_room(Some(user.id), name, mode, &key).await?;
    app.audit(
        &user,
        "room.create",
        Subject { room: Some(id), detail: Some(json!({ "name": name, "mode": mode })), ..Subject::default() },
    )
    .await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "stream_key": obs_key(id, &key) }))))
}

#[derive(Deserialize)]
struct RoomChange {
    name: Option<String>,
    mode: Option<Mode>,
}

async fn update_room(
    Host(user): Host,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<RoomChange>,
) -> Result<StatusCode, ApiError> {
    let name = change.name.as_deref().map(valid_name).transpose()?;
    let mode = change.mode.as_ref().map(Mode::name);
    let status = changed(&app.store.update_room(id, name, mode).await?)?;
    app.audit(
        &user,
        "room.update",
        Subject { room: Some(id), detail: Some(json!({ "name": name, "mode": mode })), ..Subject::default() },
    )
    .await;
    Ok(status)
}

async fn delete_room(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let status = changed(&app.store.delete_room(id).await?)?;
    app.audit(&user, "room.delete", Subject { room: Some(id), ..Subject::default() }).await;
    Ok(status)
}

fn changed(result: &Changed) -> Result<StatusCode, ApiError> {
    match result {
        Changed::Yes => Ok(StatusCode::NO_CONTENT),
        Changed::Busy => Err(ApiError::Conflict("end the active broadcast first")),
        Changed::NotFound => Err(ApiError::NotFound),
    }
}

fn valid_name(name: &str) -> Result<&str, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::Invalid("the name must have 1 to 100 characters"));
    }
    Ok(name)
}

/// Everything OBS needs in its stream key field.
fn obs_key(room: Uuid, key: &str) -> String {
    format!("{room}?key={key}")
}

async fn get_room(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let room = RoomSummary::new(app.store.room(id).await?.ok_or(ApiError::NotFound)?, &user);
    let expires = unix_now() + PLAYBACK_SECONDS;
    let query = app.signer.query(id, expires);
    Ok(Json(json!({
        "room": room,
        "playback": {
            "expires": expires,
            "flv": format!("/live/{id}.flv?{query}"),
            "hls": format!("/live/{id}.m3u8?{query}"),
            "whep": format!("/rtc/v1/whep/?app=live&stream={id}&{query}"),
        },
    })))
}

async fn list_recordings(_: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Value>>, ApiError> {
    app.store.room(id).await?.ok_or(ApiError::NotFound)?;
    let expires = unix_now() + REPLAY_SECONDS;
    let recordings = app.store.recordings(id).await?.into_iter().map(|r| {
        let url = r.duration_ms.map(|_| app.signer.replay_path(r.id, expires));
        json!({ "id": r.id, "started_ms": r.started_ms, "duration_ms": r.duration_ms, "url": url })
    });
    Ok(Json(recordings.collect()))
}

/// Lets the file server ask whether a request for a replay is signed.
async fn authorize_replay(State(app): AppState, headers: HeaderMap) -> StatusCode {
    let path = headers.get("x-forwarded-uri").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if app.signer.verify_replay(path, unix_now()) { StatusCode::NO_CONTENT } else { StatusCode::UNAUTHORIZED }
}

async fn reset_stream_key(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let key = random_secret();
    if !app.store.reset_stream_key(id, &key).await? {
        return Err(ApiError::NotFound);
    }
    app.audit(&user, "key.reset", Subject { room: Some(id), ..Subject::default() }).await;
    Ok(Json(json!({ "stream_key": obs_key(id, &key) })))
}

async fn create_broadcast(
    Host(user): Host,
    State(app): AppState,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    app.store.room(id).await?.ok_or(ApiError::NotFound)?;
    let broadcast =
        app.store.create_broadcast(id).await?.ok_or(ApiError::Conflict("the room already has an active broadcast"))?;
    app.audit(&user, "broadcast.start", Subject { room: Some(id), ..Subject::default() }).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": broadcast }))))
}

async fn end_broadcast(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if !app.store.end_broadcast(id, Some(user.id)).await? {
        return Err(ApiError::Conflict("the room has no active broadcast"));
    }
    app.wake.notify_one();
    app.audit(&user, "broadcast.end", Subject { room: Some(id), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn issue_whip(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let token = random_secret();
    if !app.store.issue_whip(id, &token).await? {
        return Err(ApiError::Conflict("the room has no active standard broadcast"));
    }
    app.audit(&user, "whip.issue", Subject { room: Some(id), ..Subject::default() }).await;
    Ok(Json(json!({ "url": format!("/rtc/v1/whip/?app=live&stream={id}&token={token}") })))
}

async fn active_stage(app: &App, room: Uuid) -> Result<Uuid, ApiError> {
    app.store.stage(room).await?.ok_or(ApiError::Conflict("the room has no active co-host broadcast"))
}

async fn join_as_host(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let token = app.stage.token(active_stage(&app, id).await?, HOST, HOST)?;
    app.audit(&user, "stage.join", Subject { room: Some(id), ..Subject::default() }).await;
    Ok(Json(json!({ "url": app.stage_url, "token": token })))
}

async fn list_members(_: Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Value>>, ApiError> {
    let members = app.store.members(active_stage(&app, id).await?).await?;
    Ok(Json(members.into_iter().map(|m| json!({ "id": m.id, "name": m.name, "status": m.status })).collect()))
}

async fn accept_member(
    Host(user): Host,
    State(app): AppState,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let result = match app.store.accept_member(active_stage(&app, id).await?, member).await? {
        Accepted::Yes => Ok(StatusCode::NO_CONTENT),
        Accepted::StageFull => Err(ApiError::Conflict("the stage is full")),
        Accepted::NoSuchRequest => Err(ApiError::Conflict("the request is no longer waiting")),
    };
    if result.is_ok() {
        app.audit(&user, "guest.accept", Subject { room: Some(id), guest: Some(member), ..Subject::default() }).await;
    }
    result
}

async fn dismiss_member(
    Host(user): Host,
    State(app): AppState,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    if !app.store.dismiss_member(active_stage(&app, id).await?, member).await? {
        return Err(ApiError::Conflict("the guest is not on stage"));
    }
    app.wake.notify_one();
    app.audit(&user, "guest.dismiss", Subject { room: Some(id), guest: Some(member), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn mute_member(
    Host(user): Host,
    State(app): AppState,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    if !app.stage.mute(active_stage(&app, id).await?, &member.to_string()).await? {
        return Err(ApiError::Conflict("the guest has no microphone on stage"));
    }
    app.audit(&user, "guest.mute", Subject { room: Some(id), guest: Some(member), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SeatRequest {
    name: String,
}

async fn request_seat(
    user: User,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(request): Json<SeatRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (name, secret) = (valid_name(&request.name)?, random_secret());
    let seat = app.store.request_seat(active_stage(&app, id).await?, Some(user.id), name, &secret).await?;
    let seat = seat.ok_or(ApiError::Conflict("too many requests are waiting"))?;
    Ok((StatusCode::CREATED, Json(json!({ "id": seat, "secret": secret }))))
}

/// Tells a guest the state of the request and, once accepted, how to join.
async fn seat(Guest(member): Guest, State(app): AppState) -> Result<Json<Value>, ApiError> {
    if member.status != "accepted" {
        return Ok(Json(json!({ "status": member.status })));
    }
    let token = app.stage.token(member.broadcast_id, &member.id.to_string(), &member.name)?;
    Ok(Json(json!({ "status": member.status, "url": app.stage_url, "token": token })))
}

async fn leave_stage(Guest(member): Guest, State(app): AppState) -> Result<StatusCode, ApiError> {
    app.store.leave_stage(member.id).await?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// LiveKit events only start a reconcile round, which reads the real state.
async fn livekit_hook(State(app): AppState, headers: HeaderMap, body: String) -> Result<StatusCode, ApiError> {
    let token = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or_default();
    WebhookReceiver::new(app.stage_verifier.clone()).receive(&body, token).map_err(|_| ApiError::Unauthorized)?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct HookAuth {
    secret: String,
}

#[derive(Deserialize)]
struct Hook {
    action: String,
    client_id: String,
    app: String,
    stream: String,
    #[serde(default)]
    param: String,
}

#[derive(Default, Deserialize)]
struct HookParams {
    key: Option<String>,
    token: Option<String>,
    composite: Option<String>,
    exp: Option<u64>,
    sig: Option<String>,
}

async fn srs_hook(State(app): AppState, Query(auth): Query<HookAuth>, Json(hook): Json<Hook>) -> Result<Json<Value>, ApiError> {
    if hash(&auth.secret) != app.hook_secret_hash {
        return Err(ApiError::Unauthorized);
    }
    let allowed = match Uuid::parse_str(&hook.stream) {
        Ok(room) if hook.app == "live" => handle_hook(&app, room, &hook).await?,
        _ => false,
    };
    tracing::info!(action = hook.action, stream = hook.stream, client = hook.client_id, allowed, "media callback");
    Ok(Json(json!({ "code": i32::from(!allowed) })))
}

async fn handle_hook(app: &App, room: Uuid, hook: &Hook) -> Result<bool, ApiError> {
    let query = format!("http://srs/?{}", hook.param.trim_start_matches('?'));
    let params = query.parse().ok().and_then(|uri| Query::<HookParams>::try_from_uri(&uri).ok()).map(|q| q.0).unwrap_or_default();
    match hook.action.as_str() {
        "on_publish" => {
            let credential = match (&params.key, &params.token, &params.composite) {
                (Some(key), None, None) => PublishCredential::StreamKey(key),
                (None, Some(token), None) => PublishCredential::Whip(token),
                (None, None, Some(key)) => PublishCredential::Composite(key),
                _ => return Ok(false),
            };
            let accepted = app.store.accept_publisher(room, &hook.client_id, credential).await?;
            if accepted {
                app.wake.notify_one();
            }
            Ok(accepted)
        }
        "on_unpublish" => {
            app.store.publisher_lost(room, &hook.client_id).await?;
            Ok(true)
        }
        "on_play" => Ok(match (params.exp, &params.sig) {
            (Some(expires), Some(signature)) => app.signer.verify(room, expires, signature, unix_now()),
            _ => false,
        }),
        _ => Ok(false),
    }
}
