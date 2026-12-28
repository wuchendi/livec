//! Public API and the internal endpoints for the media servers.

mod accounts;
mod auth;
mod broadcasts;
mod chat;
mod error;
mod internal;
mod playback;
mod rooms;
mod stage;

use std::{
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request, State},
    http::Method,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};
use livekit_api::access_token::TokenVerifier;
use tokio::{sync::Notify, time::timeout};
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use uuid::Uuid;

use crate::{
    accounts::User,
    client::Client,
    credential::{PlaybackSigner, hash},
    limits::{ConnectionLimiter, Pace, RateLimiter},
    metrics::Metrics,
    presence::Presence,
    stage::LiveKit,
    store::{Store, Subject},
};
use error::ApiError;
pub use internal::internal_router;

const REQUEST_SECONDS: u64 = 10;
const MAX_BODY: usize = 64 * 1024;
const SIGN_IN_WINDOW: Duration = Duration::from_secs(300);

pub struct Config {
    pub playback_secret: String,
    pub hook_secret: String,
    /// Address of the stage server for browsers.
    pub stage_url: String,
    pub stage_verifier: TokenVerifier,
}

pub struct App {
    pub store: Store,
    pub signer: PlaybackSigner,
    pub wake: Arc<Notify>,
    /// Ends the open chats, which would otherwise keep the service from stopping.
    pub stop: CancellationToken,
    metrics: Metrics,
    presence: Presence,
    stage: LiveKit,
    stage_url: String,
    stage_verifier: TokenVerifier,
    hook_secret_hash: Vec<u8>,
    /// Chat connections by user.
    chat_limit: ConnectionLimiter<Uuid>,
    /// Messages by user.
    message_limit: RateLimiter<Uuid>,
    /// Messages by room and user, in rooms with a pause.
    message_pace: Pace<(Uuid, Uuid)>,
    /// Wrong passwords by network. Not by username, because then anybody could lock out an admin.
    sign_in_limit: RateLimiter<Option<IpAddr>>,
    /// Audit entries about networks that reached the limit.
    sign_in_notice: RateLimiter<Option<IpAddr>>,
}

impl App {
    pub fn new(store: Store, stage: LiveKit, config: Config) -> Self {
        Self {
            store,
            stage,
            signer: PlaybackSigner::new(&config.playback_secret),
            wake: Arc::new(Notify::new()),
            stop: CancellationToken::new(),
            metrics: Metrics::default(),
            presence: Presence::default(),
            stage_url: config.stage_url,
            stage_verifier: config.stage_verifier,
            hook_secret_hash: hash(&config.hook_secret),
            chat_limit: ConnectionLimiter::new(5),
            message_limit: RateLimiter::new(5, Duration::from_secs(10)),
            message_pace: Pace::default(),
            sign_in_limit: RateLimiter::new(20, SIGN_IN_WINDOW),
            sign_in_notice: RateLimiter::new(1, SIGN_IN_WINDOW),
        }
    }

    /// Records what a user did.
    async fn audit(&self, user: &User, action: &str, subject: Subject) {
        self.store.audit(Some(user), action, subject).await;
    }
}

type AppState = State<Arc<App>>;

pub fn public_router(app: Arc<App>) -> Router {
    Router::new()
        .route("/livez", get(|| async { "ok" }))
        .route("/api/session", post(accounts::sign_in).delete(accounts::sign_out))
        .route("/api/me", get(accounts::me))
        .route("/api/me/password", put(accounts::change_password))
        .route("/api/users", get(accounts::list_users).post(accounts::create_user))
        .route("/api/users/{id}", patch(accounts::update_user).delete(accounts::delete_user))
        .route("/api/users/{id}/ban", put(accounts::ban_user).delete(accounts::unban_user))
        .route("/api/audit", get(accounts::audit_log))
        .route("/api/rooms", get(rooms::list).post(rooms::create))
        .route("/api/rooms/{id}", get(rooms::get).patch(rooms::update).delete(rooms::delete))
        .route("/api/rooms/{id}/playback", post(playback::report))
        .route("/api/rooms/{id}/recordings", get(rooms::recordings))
        .route("/api/rooms/{id}/broadcast", post(broadcasts::start).delete(broadcasts::end))
        .route("/api/rooms/{id}/stream-key", post(broadcasts::new_stream_key))
        .route("/api/rooms/{id}/whip", post(broadcasts::issue_whip))
        .route("/api/rooms/{id}/stage", get(stage::list_members).post(stage::join_as_host))
        .route("/api/rooms/{id}/stage/seat", get(stage::seat).post(stage::request_seat).delete(stage::leave))
        .route("/api/rooms/{id}/stage/members/{member}", delete(stage::dismiss))
        .route("/api/rooms/{id}/stage/members/{member}/accept", post(stage::accept))
        .route("/api/rooms/{id}/stage/members/{member}/mute", post(stage::mute))
        .route("/api/rooms/{id}/messages", get(chat::follow).post(chat::post_message))
        .route("/api/rooms/{id}/messages/{message}", delete(chat::delete_message))
        .route("/api/rooms/{id}/mutes", get(chat::list_muted))
        .route("/api/rooms/{id}/mutes/{user}", put(chat::mute).delete(chat::unmute))
        .with_state(app.clone())
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(limit_time))
        .layer(middleware::from_fn(auth::refuse_other_sites))
        .layer(middleware::from_fn_with_state(app, log_request))
}

/// Covers everything until the response starts, so the chat may stay open longer.
async fn limit_time(request: Request, next: Next) -> Response {
    let response = timeout(Duration::from_secs(REQUEST_SECONDS), next.run(request)).await;
    response.unwrap_or_else(|_| ApiError::TIMEOUT.into_response())
}

/// Measures every request and writes a line. Successful reads and reports of players come all the time and only show at
/// debug level.
async fn log_request(State(app): AppState, request: Request, next: Next) -> Response {
    let (method, path, start) = (request.method().clone(), request.uri().path().to_owned(), Instant::now());
    let client = Client::of(request.headers());
    let ip = client.ip.map(tracing::field::display);
    // The span adds the id to every line that the request causes
    let span = tracing::error_span!("request", id = client.request_id.map(tracing::field::display));
    let answer = async move {
        let response = next.run(request).await;
        let (status, time) = (response.status(), start.elapsed());
        app.metrics.answered(status, time);
        let ms = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        if (method == Method::GET || path.ends_with("/playback")) && status.is_success() {
            tracing::debug!(%method, path, status = status.as_u16(), ms, ip, "request");
        } else {
            tracing::info!(%method, path, status = status.as_u16(), ms, ip, "request");
        }
        response
    };
    client.scope(answer.instrument(span)).await
}
