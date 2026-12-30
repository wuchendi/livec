//! Rooms, and the addresses for watching them.

mod dto;
mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    account::{Role, User},
    playback::FILES_SECONDS,
};
use crate::{
    app::{App, AppState},
    auth::{Host, Streamer},
    error::ApiError,
    kit::{credential::unix_now, limits::MAX_PAUSE},
};
use dto::{Listing, NewRoom, RoomChange, RoomSummary, Scope};
pub use repo::{Changed, Mode, Room, RoomEdit};

/// Rooms on the start page.
const LIST_LENGTH: usize = 100;
/// FLV is checked once, when the player connects.
const FLV_SECONDS: u64 = 300;

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms", routing::get(list).post(create))
        .route("/api/rooms/{id}", routing::get(get).patch(update).delete(delete))
}

async fn list(
    user: User,
    State(app): AppState,
    Query(Listing { scope }): Query<Listing>,
) -> Result<Json<Vec<RoomSummary>>, ApiError> {
    let rooms = match scope {
        Scope::Watch => app.store.rooms(LIST_LENGTH, |_| true),
        Scope::Own => app.store.rooms(usize::MAX, |room| room.owner_id == Some(user.id)),
        Scope::All if user.role == Role::Admin => app.store.rooms(usize::MAX, |_| true),
        Scope::All => return Err(ApiError::FORBIDDEN),
    };
    let online = app.presence.count();
    Ok(Json(rooms.into_iter().map(|room| RoomSummary::new(room, Some(&user), &online)).collect()))
}

async fn create(
    Streamer(user): Streamer,
    State(app): AppState,
    Json(room): Json<NewRoom>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (name, mode) = (valid_name(&room.name)?, room.mode);
    let description = valid_description(&room.description)?;
    app.check_mode(mode)?;
    let id = app.store.create_room(user.id, name, mode, description, Some(&user)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn update(
    Host(user): Host,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<RoomChange>,
) -> Result<StatusCode, ApiError> {
    let edit = RoomEdit {
        name: change.name.as_deref().map(valid_name).transpose()?,
        mode: change.mode,
        description: change.description.as_deref().map(valid_description).transpose()?,
        chat_pause_seconds: change.chat_pause_seconds,
    };
    if edit.chat_pause_seconds.is_some_and(|seconds| !(0..=MAX_PAUSE.as_secs()).contains(&seconds.try_into().unwrap_or(u64::MAX)))
    {
        return Err(ApiError::invalid("invalid_pause"));
    }
    let old = app.store.room(id).ok_or(ApiError::NO_ROOM)?.mode;
    if let Some(mode) = edit.mode.filter(|mode| *mode != old) {
        app.check_mode(mode)?;
    }
    changed(&app.store.update_room(id, edit, Some(&user)).await?)
}

async fn delete(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    changed(&app.store.delete_room(id, Some(&user)).await?)
}

fn changed(result: &Changed) -> Result<StatusCode, ApiError> {
    match result {
        Changed::Yes => Ok(StatusCode::NO_CONTENT),
        Changed::Busy => Err(ApiError::conflict("broadcast_active")),
        Changed::NotFound => Err(ApiError::NO_ROOM),
    }
}

fn valid_name(name: &str) -> Result<&str, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 { Err(ApiError::invalid("invalid_name")) } else { Ok(name) }
}

fn valid_description(text: &str) -> Result<&str, ApiError> {
    let text = text.trim();
    if text.chars().count() > 500 { Err(ApiError::invalid("invalid_description")) } else { Ok(text) }
}

async fn get(user: Option<User>, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let room = RoomSummary::new(app.store.room(id).ok_or(ApiError::NO_ROOM)?, user.as_ref(), &app.presence.count());
    let now = unix_now();
    Ok(Json(json!({
        "room": room,
        "playback": {
            "flv": format!("/live/{id}.flv?{}", app.signer.query(id, now + FLV_SECONDS)),
            "hls": app.signer.playlist("live", id, now + FILES_SECONDS),
        },
    })))
}
