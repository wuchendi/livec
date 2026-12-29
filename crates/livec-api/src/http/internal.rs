//! Endpoints for SRS, LiveKit, the front and Prometheus. They must not be public.

use std::{collections::HashMap, sync::Arc};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    middleware,
    routing::{get, post},
};
use livekit_api::webhooks::WebhookReceiver;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{App, AppState, error::ApiError, finish_changes};
use crate::{
    credential::{hash, unix_now},
    store::{PublishCredential, Room},
};

pub fn internal_router(app: Arc<App>) -> Router {
    Router::new()
        .route("/hooks/srs", post(srs_hook))
        .route("/hooks/livekit", post(livekit_hook))
        .route("/authorize/files", get(authorize_files))
        .route("/metrics", get(metrics))
        .with_state(app.clone())
        .layer(middleware::from_fn_with_state(app.changes.clone(), finish_changes))
}

async fn metrics(State(app): AppState) -> Result<String, StatusCode> {
    let mut broadcasts = HashMap::new();
    for status in app.store.rooms(usize::MAX, Room::is_active).into_iter().filter_map(|room| room.status) {
        *broadcasts.entry(status).or_default() += 1;
    }
    let online = app.presence.count().values().sum();
    app.metrics.render(&broadcasts, online).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Tells the front whether the path of an HLS file is signed.
async fn authorize_files(State(app): AppState, headers: HeaderMap) -> StatusCode {
    let path = headers.get("x-forwarded-uri").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if app.signer.verify_file(path, unix_now()) { StatusCode::NO_CONTENT } else { StatusCode::UNAUTHORIZED }
}

/// LiveKit events only start a reconcile round, which reads the real state.
async fn livekit_hook(State(app): AppState, headers: HeaderMap, body: String) -> Result<StatusCode, ApiError> {
    let token = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or_default();
    WebhookReceiver::new(app.stage_verifier.clone()).receive(&body, token).map_err(|_| ApiError::FORBIDDEN)?;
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
        return Err(ApiError::FORBIDDEN);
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
