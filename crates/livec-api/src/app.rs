//! What all requests share.

use std::{net::IpAddr, sync::Arc, time::Duration};

use axum::extract::State;
use livekit_api::access_token::TokenVerifier;
use tokio::sync::Notify;
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use uuid::Uuid;

use crate::{
    error::ApiError,
    kit::{
        credential::{PlaybackSigner, hash},
        limits::{ConnectionLimiter, Pace, RateLimiter},
    },
    metrics::Metrics,
    modules::{
        account::User,
        audit::Subject,
        chat::Presence,
        cover::{Covers, Taking},
        notification::{Alertmanager, Sender},
        playback::{Transcoder, Transcoding},
        recording::{Exporter, Exporting},
        room::Mode,
    },
    servers::livekit::LiveKit,
    store::Store,
};

const PASSWORD_WINDOW: Duration = Duration::from_secs(300);

pub struct Config {
    pub playback_secret: String,
    pub hook_secret: String,
    /// Address of the stage server for browsers.
    pub stage_url: String,
    pub stage_verifier: TokenVerifier,
    pub alertmanager: Alertmanager,
    /// Address of the interface for Telegram bots.
    pub telegram_url: String,
    /// This installation offers co-hosting.
    pub has_cohost: bool,
    pub transcoding: Transcoding,
    pub taking: Taking,
    pub exporting: Exporting,
}

pub struct App {
    pub store: Store,
    pub signer: PlaybackSigner,
    pub transcoder: Arc<Transcoder>,
    pub covers: Covers,
    pub exporter: Exporter,
    pub wake: Arc<Notify>,
    /// Ends the open chats, which would otherwise keep the service from stopping.
    pub stop: CancellationToken,
    /// Requests that change something, which may outlive their connection.
    pub changes: TaskTracker,
    pub alertmanager: Alertmanager,
    pub(crate) sender: Sender,
    pub(crate) metrics: Metrics,
    pub(crate) presence: Presence,
    pub(crate) stage: LiveKit,
    pub(crate) stage_url: String,
    pub(crate) stage_verifier: TokenVerifier,
    pub(crate) has_cohost: bool,
    pub(crate) hook_secret_hash: Vec<u8>,
    /// Chat connections by user.
    pub(crate) chat_limit: ConnectionLimiter<Uuid>,
    /// Chat connections of guests by network. Not by fingerprint, because equal phones have the same one.
    pub(crate) guest_limit: ConnectionLimiter<Option<IpAddr>>,
    /// Messages by user.
    pub(crate) message_limit: RateLimiter<Uuid>,
    /// Messages by room and user, in rooms with a pause.
    pub(crate) message_pace: Pace<(Uuid, Uuid)>,
    /// Reports by user.
    pub(crate) report_limit: RateLimiter<Uuid>,
    /// Requests for a seat by user.
    pub(crate) seat_limit: RateLimiter<Uuid>,
    /// Joins of meetings by user.
    pub(crate) join_limit: RateLimiter<Uuid>,
    /// New guests of meetings by network.
    pub(crate) name_limit: RateLimiter<Option<IpAddr>>,
    /// Wrong passwords by network. Not by username, because then anybody could lock out an admin.
    pub(crate) sign_in_limit: RateLimiter<Option<IpAddr>>,
    /// Audit entries about networks that reached the limit.
    pub(crate) sign_in_notice: RateLimiter<Option<IpAddr>>,
    /// The same for the passwords of rooms and meetings.
    pub(crate) entry_limit: RateLimiter<Option<IpAddr>>,
    pub(crate) entry_notice: RateLimiter<Option<IpAddr>>,
}

impl App {
    pub fn new(store: Store, stage: LiveKit, config: Config) -> Self {
        Self {
            metrics: Metrics::new(store.refresh_seconds.clone(), store.background.clone()),
            store,
            stage,
            signer: PlaybackSigner::new(&config.playback_secret),
            transcoder: Arc::new(Transcoder::new(config.transcoding)),
            covers: Covers::new(config.taking),
            exporter: Exporter::new(config.exporting),
            wake: Arc::new(Notify::new()),
            stop: CancellationToken::new(),
            changes: TaskTracker::new(),
            presence: Presence::default(),
            stage_url: config.stage_url,
            stage_verifier: config.stage_verifier,
            has_cohost: config.has_cohost,
            alertmanager: config.alertmanager,
            sender: Sender::new(config.telegram_url),
            hook_secret_hash: hash(&config.hook_secret),
            chat_limit: ConnectionLimiter::new(5),
            // Many phones share the address of their provider
            guest_limit: ConnectionLimiter::new(200),
            message_limit: RateLimiter::new(5, Duration::from_secs(10)),
            message_pace: Pace::default(),
            report_limit: RateLimiter::new(5, Duration::from_secs(600)),
            seat_limit: RateLimiter::new(5, Duration::from_secs(60)),
            join_limit: RateLimiter::new(10, Duration::from_secs(60)),
            name_limit: RateLimiter::new(30, PASSWORD_WINDOW),
            sign_in_limit: RateLimiter::new(20, PASSWORD_WINDOW),
            sign_in_notice: RateLimiter::new(1, PASSWORD_WINDOW),
            entry_limit: RateLimiter::new(20, PASSWORD_WINDOW),
            entry_notice: RateLimiter::new(1, PASSWORD_WINDOW),
        }
    }

    /// Refuses a mode that this installation does not offer.
    pub(crate) fn check_mode(&self, mode: Mode) -> Result<(), ApiError> {
        if mode == Mode::Cohost && !self.has_cohost { Err(ApiError::conflict("mode_unavailable")) } else { Ok(()) }
    }

    /// Records what a user did.
    pub(crate) async fn audit(&self, user: &User, action: &str, subject: Subject) {
        self.store.audit(Some(user), action, subject).await;
    }
}

pub(crate) type AppState = State<Arc<App>>;
