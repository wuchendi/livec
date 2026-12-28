//! Starting and ending a broadcast, and the addresses for publishing it.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{AppState, auth::Host, error::ApiError};
use crate::{credential::random_secret, store::Subject};

pub async fn start(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if app.store.create_broadcast(id).await?.is_none() {
        let room = app.store.room(id).ok_or(ApiError::NO_ROOM)?;
        return Err(ApiError::conflict(if room.is_active() { "broadcast_active" } else { "other_broadcast_active" }));
    }
    app.audit(&user, "broadcast.start", Subject::room(id)).await;
    Ok(StatusCode::CREATED)
}

pub async fn end(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if !app.store.end_broadcast(id, user.id).await? {
        return Err(ApiError::NO_BROADCAST);
    }
    app.wake.notify_one();
    app.audit(&user, "broadcast.end", Subject::room(id)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Gives an address for OBS that stays valid until the next one is made.
pub async fn new_stream_key(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let key = random_secret();
    if !app.store.set_stream_key(id, &key).await? {
        return Err(ApiError::NO_ROOM);
    }
    app.audit(&user, "key.reset", Subject::room(id)).await;
    Ok(whip_url(id, "key", &key))
}

/// Gives a browser an address for one connection.
pub async fn issue_whip(_: Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let token = random_secret();
    if !app.store.issue_whip(id, &token).await? {
        return Err(ApiError::NO_BROADCAST);
    }
    Ok(whip_url(id, "token", &token))
}

fn whip_url(room: Uuid, parameter: &str, secret: &str) -> Json<Value> {
    Json(json!({ "url": format!("/rtc/v1/whip/?app=live&stream={room}&{parameter}={secret}") }))
}
