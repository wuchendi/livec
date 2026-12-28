//! Rooms, and the addresses for watching them.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{
    AppState,
    auth::{Host, Streamer},
    error::ApiError,
};
use crate::{
    accounts::{Role, User},
    credential::unix_now,
    limits::MAX_PAUSE,
    store::{Changed, Room, RoomEdit, Subject},
};

/// Rooms on the start page.
const LIST_LENGTH: usize = 100;
/// FLV is checked once, when the player connects.
const FLV_SECONDS: u64 = 300;
/// HLS and replays are checked for every file, so this has to cover a whole show with breaks.
const FILES_SECONDS: u64 = 12 * 3600;

#[derive(Serialize)]
pub struct RoomSummary {
    id: Uuid,
    name: String,
    mode: String,
    description: String,
    /// How long people wait between two messages.
    chat_pause_seconds: i32,
    /// People in the room, without the owner.
    online: usize,
    status: Option<String>,
    end_reason: Option<String>,
    live_ms: Option<i64>,
    can_manage: bool,
    /// Username, for those who manage the room.
    owner: Option<String>,
}

impl RoomSummary {
    fn new(room: Room, user: &User, online: &HashMap<Uuid, usize>) -> Self {
        let can_manage = user.can_manage(room.owner_id);
        Self {
            id: room.id,
            name: room.name,
            mode: room.mode,
            description: room.description,
            chat_pause_seconds: room.chat_pause_seconds,
            online: online.get(&room.id).copied().unwrap_or_default(),
            status: room.status,
            end_reason: room.end_reason,
            live_ms: room.live_ms,
            can_manage,
            owner: room.owner.filter(|_| can_manage),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    /// What the start page shows.
    #[default]
    Watch,
    /// The rooms of the user.
    Own,
    /// Every room, for admins.
    All,
}

#[derive(Deserialize)]
pub struct Listing {
    #[serde(default)]
    scope: Scope,
}

pub async fn list(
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
    Ok(Json(rooms.into_iter().map(|room| RoomSummary::new(room, &user, &online)).collect()))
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
pub struct NewRoom {
    name: String,
    mode: Mode,
    #[serde(default)]
    description: String,
}

pub async fn create(
    Streamer(user): Streamer,
    State(app): AppState,
    Json(room): Json<NewRoom>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (name, mode) = (valid_name(&room.name)?, room.mode.name());
    let description = valid_description(&room.description)?;
    let id = app.store.create_room(user.id, name, mode, description).await?;
    app.audit(&user, "room.create", Subject::room(id).with(json!({ "name": name, "mode": mode }))).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[derive(Deserialize)]
pub struct RoomChange {
    name: Option<String>,
    mode: Option<Mode>,
    description: Option<String>,
    chat_pause_seconds: Option<i32>,
}

pub async fn update(
    Host(user): Host,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<RoomChange>,
) -> Result<StatusCode, ApiError> {
    let edit = RoomEdit {
        name: change.name.as_deref().map(valid_name).transpose()?,
        mode: change.mode.as_ref().map(Mode::name),
        description: change.description.as_deref().map(valid_description).transpose()?,
        chat_pause_seconds: change.chat_pause_seconds,
    };
    if edit.chat_pause_seconds.is_some_and(|seconds| !(0..=MAX_PAUSE.as_secs()).contains(&seconds.try_into().unwrap_or(u64::MAX)))
    {
        return Err(ApiError::invalid("invalid_pause"));
    }
    let old = app.store.room(id).ok_or(ApiError::NO_ROOM)?;
    let status = changed(&app.store.update_room(id, edit).await?)?;
    let fields = [
        ("name", json!(old.name), json!(edit.name)),
        ("mode", json!(old.mode), json!(edit.mode)),
        ("description", json!(old.description), json!(edit.description)),
        ("chat_pause_seconds", json!(old.chat_pause_seconds), json!(edit.chat_pause_seconds)),
    ];
    let changes: Map<_, _> = fields
        .into_iter()
        .filter(|(_, old, new)| !new.is_null() && new != old)
        .map(|(field, old, new)| (field.into(), json!([old, new])))
        .collect();
    if !changes.is_empty() {
        app.audit(&user, "room.update", Subject::room(id).with(json!({ "changes": changes }))).await;
    }
    Ok(status)
}

pub async fn delete(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let status = changed(&app.store.delete_room(id).await?)?;
    app.audit(&user, "room.delete", Subject::room(id)).await;
    Ok(status)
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

pub async fn get(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let room = RoomSummary::new(app.store.room(id).ok_or(ApiError::NO_ROOM)?, &user, &app.presence.count());
    let now = unix_now();
    Ok(Json(json!({
        "room": room,
        "playback": {
            "flv": format!("/live/{id}.flv?{}", app.signer.query(id, now + FLV_SECONDS)),
            "hls": app.signer.playlist("live", id, now + FILES_SECONDS),
        },
    })))
}

pub async fn recordings(_: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Value>>, ApiError> {
    app.store.room(id).ok_or(ApiError::NO_ROOM)?;
    let expires = unix_now() + FILES_SECONDS;
    let recordings = app.store.recordings(id).into_iter().map(|r| {
        let url = r.duration_ms.map(|_| app.signer.playlist("replay", r.id, expires));
        json!({ "id": r.id, "started_ms": r.started_ms, "duration_ms": r.duration_ms, "url": url })
    });
    Ok(Json(recordings.collect()))
}
