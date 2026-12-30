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
use uuid::Uuid;

use super::{broadcast::PublishCredential, room::Holder};
use crate::{
    app::{App, AppState},
    error::ApiError,
    kit::credential::{hash, unix_now},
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
    #[serde(flatten)]
    holder: Holder,
}

async fn srs_hook(State(app): AppState, Query(auth): Query<HookAuth>, Json(hook): Json<Hook>) -> Result<Json<Value>, ApiError> {
    auth.check(&app)?;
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
        "on_play" => {
            let (Some(expires), Some(signature), holder) = (params.exp, &params.sig, params.holder) else { return Ok(false) };
            if !app.signer.verify(room, &holder.to_query(), expires, signature, unix_now())
                || !app.store.admits(room, &holder).await?
            {
                return Ok(false);
            }
            app.store.players().add(&hook.client_id, room, holder);
            Ok(true)
        }
        _ => Ok(false),
    }
}
