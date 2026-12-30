//! Starting and ending a broadcast, and the addresses for publishing it.

mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::post,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    app::{App, AppState},
    auth::Host,
    error::ApiError,
    kit::credential::random_secret,
};
pub(crate) use repo::end_broadcasts;
pub use repo::{ActiveBroadcast, EndReason, Ended, PublishCredential, Status};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms/{id}/broadcast", post(start).delete(end))
        .route("/api/rooms/{id}/stream-key", post(new_stream_key))
        .route("/api/rooms/{id}/whip", post(issue_whip))
}

async fn start(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    app.check_mode(app.store.room(id).ok_or(ApiError::NO_ROOM)?.mode)?;
    if app.store.create_broadcast(id, Some(&user)).await?.is_none() {
        let room = app.store.room(id).ok_or(ApiError::NO_ROOM)?;
        return Err(ApiError::conflict(if room.is_active() { "broadcast_active" } else { "other_broadcast_active" }));
    }
    Ok(StatusCode::CREATED)
}

async fn end(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    app.store.end_broadcast(id, &user).await?.ok_or(ApiError::NO_BROADCAST)?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// Gives an address for OBS that stays valid until the next one is made.
async fn new_stream_key(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let key = random_secret();
    if !app.store.set_stream_key(id, &key, Some(&user)).await? {
        return Err(ApiError::NO_ROOM);
    }
    Ok(whip_url(id, "key", &key))
}

/// Gives a browser an address for one connection.
async fn issue_whip(_: Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let token = random_secret();
    if !app.store.issue_whip(id, &token).await? {
        return Err(ApiError::NO_BROADCAST);
    }
    Ok(whip_url(id, "token", &token))
}

fn whip_url(room: Uuid, parameter: &str, secret: &str) -> Json<Value> {
    Json(json!({ "url": format!("/rtc/v1/whip/?app=live&stream={room}&{parameter}={secret}") }))
}
