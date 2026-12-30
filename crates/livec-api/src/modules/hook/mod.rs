//! Callbacks of SRS and LiveKit.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    routing::post,
};
use livekit_api::webhooks::WebhookReceiver;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{broadcast::PublishCredential, room::Holder};
use crate::{
    app::{App, AppState},
    error::ApiError,
    kit::{
        credential::{hash, unix_now},
        stream::Stream,
    },
};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/hooks/srs", post(srs_hook)).route("/hooks/livekit", post(livekit_hook))
}

/// LiveKit events only start a reconcile round, which reads the real state.
async fn livekit_hook(State(app): AppState, headers: HeaderMap, body: String) -> Result<StatusCode, ApiError> {
    let token = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or_default();
    WebhookReceiver::new(app.stage_verifier.clone()).receive(&body, token).map_err(|_| ApiError::FORBIDDEN)?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// The secret that only the other services know.
#[derive(Deserialize)]
pub(crate) struct HookAuth {
    secret: String,
}

impl HookAuth {
    pub fn check(&self, app: &App) -> Result<(), ApiError> {
        if hash(&self.secret) == app.hook_secret_hash { Ok(()) } else { Err(ApiError::FORBIDDEN) }
    }
}

#[derive(Deserialize)]
struct Hook {
    action: String,
    client_id: String,
    vhost: String,
    app: String,
    stream: String,
    #[serde(default)]
    param: String,
}

impl Hook {
    /// The stream, when the names are exactly those that the service puts into addresses.
    fn stream(&self) -> Option<Stream> {
        self.stream.parse().ok().filter(|stream: &Stream| self.vhost == stream.vhost() && self.app == stream.app())
    }

    /// The parameters after those that name the stream. For WebRTC the media server passes on the whole query.
    fn params(&self, stream: Stream) -> Option<&str> {
        let webrtc = || self.param.strip_prefix(&format!("app={}&stream={stream}&", stream.app()));
        self.param.strip_prefix('?').or_else(webrtc)?.strip_prefix(stream.vhost_parameter())
    }
}

async fn srs_hook(State(app): AppState, Query(auth): Query<HookAuth>, Json(hook): Json<Hook>) -> Result<Json<Value>, ApiError> {
    auth.check(&app)?;
    let allowed = match hook.stream() {
        Some(stream) => handle_hook(&app, stream, &hook).await?,
        None => false,
    };
    tracing::info!(action = hook.action, stream = hook.stream, client = hook.client_id, allowed, "media callback");
    Ok(Json(json!({ "code": i32::from(!allowed) })))
}

async fn handle_hook(app: &App, stream: Stream, hook: &Hook) -> Result<bool, ApiError> {
    let (room, params) = (stream.room, hook.params(stream));
    let transcoder_key = params.and_then(|params| params.strip_prefix("transcoder="));
    match hook.action.as_str() {
        // Transcodes never change a broadcast
        "on_publish" if stream.quality.is_some() => Ok(transcoder_key.is_some_and(|key| app.transcoder.may_publish(stream, key))),
        "on_unpublish" if stream.quality.is_some() => Ok(true),
        "on_publish" => {
            let credential = match params.and_then(|params| params.split_once('=')) {
                Some(("key", key)) => PublishCredential::StreamKey(key),
                Some(("token", token)) => PublishCredential::Whip(token),
                Some(("composite", key)) => PublishCredential::Composite(key),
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
        "on_play" if stream.quality.is_none() && transcoder_key.is_some_and(|key| app.transcoder.may_read(room, key)) => {
            app.store.players().add_transcode(&hook.client_id);
            Ok(true)
        }
        "on_play" => {
            let Some(query) = params.filter(|query| app.signer.verify(stream, query, unix_now())) else { return Ok(false) };
            let address = format!("/?{query}").parse().ok();
            let Some(Query(holder)) = address.and_then(|uri| Query::<Holder>::try_from_uri(&uri).ok()) else { return Ok(false) };
            if !app.store.admits(room, &holder).await? || !app.transcoder.watched(stream) {
                return Ok(false);
            }
            app.store.players().add(&hook.client_id, room, holder);
            Ok(true)
        }
        _ => Ok(false),
    }
}
