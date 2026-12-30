//! Rooms, and the addresses for watching them.

mod access;
mod dto;
mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    account::{Role, User, hash_password},
    playback::FILES_SECONDS,
};
use crate::{
    app::{App, AppState},
    auth::{Host, Streamer, Visitor, pass_header},
    error::ApiError,
    kit::{credential::unix_now, limits::MAX_PAUSE},
};
pub use access::{Access, Holder};
use dto::{Entry, Invitation, Listing, NewRoom, RoomChange, RoomSummary, Scope};
pub(crate) use repo::load_rooms;
pub use repo::{Changed, Invited, Mode, Room, RoomEdit};

/// Rooms on the start page.
const LIST_LENGTH: usize = 100;
/// FLV and WHEP addresses are checked once, when the player connects.
const CONNECTION_SECONDS: u64 = 300;

const INVALID_PASSWORD: ApiError = ApiError::invalid("invalid_room_password");

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms", routing::get(list).post(create))
        .route("/api/rooms/{id}", routing::get(get).patch(update).delete(delete))
        .route("/api/rooms/{id}/entry", routing::post(enter))
        .route("/api/rooms/{id}/invitations", routing::get(list_invited).post(invite))
        .route("/api/rooms/{id}/invitations/{user}", routing::delete(uninvite))
}

async fn list(
    user: User,
    State(app): AppState,
    Query(Listing { scope }): Query<Listing>,
) -> Result<Json<Vec<RoomSummary>>, ApiError> {
    let rooms = match scope {
        Scope::Watch => {
            let holder = Holder { user: Some(user.id), entry: None };
            app.store.rooms(LIST_LENGTH, |room| room.access != Access::Private || room.admit(&holder, Some(&user)).is_ok())
        }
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
    if (room.access == Access::Password) != room.password.is_some() {
        return Err(INVALID_PASSWORD);
    }
    let password_hash = hash_room_password(room.password.as_deref()).await?;
    let lock = (room.access, password_hash.as_deref());
    let id = app.store.create_room_with_access(user.id, name, mode, description, lock, Some(&user)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn update(
    Host(user): Host,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<RoomChange>,
) -> Result<StatusCode, ApiError> {
    let password_hash = hash_room_password(change.password.as_deref()).await?;
    let edit = RoomEdit {
        name: change.name.as_deref().map(valid_name).transpose()?,
        mode: change.mode,
        description: change.description.as_deref().map(valid_description).transpose()?,
        chat_pause_seconds: change.chat_pause_seconds,
        access: change.access,
        password_hash: password_hash.as_deref(),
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
        Changed::NoPassword => Err(INVALID_PASSWORD),
        Changed::NotFound => Err(ApiError::NO_ROOM),
    }
}

async fn hash_room_password(password: Option<&str>) -> Result<Option<String>, ApiError> {
    match password {
        Some(password) if !(4..=64).contains(&password.chars().count()) => Err(INVALID_PASSWORD),
        Some(password) => Ok(Some(hash_password(password).await?)),
        None => Ok(None),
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

/// Exchanges the password of the room for a pass in a cookie.
async fn enter(
    user: Option<User>,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(entry): Json<Entry>,
) -> Result<impl IntoResponse, ApiError> {
    let room = app.store.room(id).ok_or(ApiError::NO_ROOM)?;
    let pass = app.enter(&room, &entry.password, user.as_ref()).await?;
    Ok((StatusCode::NO_CONTENT, pass_header(id, &pass)))
}

async fn list_invited(_: Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Invited>>, ApiError> {
    Ok(Json(app.store.invited_users(id).await?))
}

async fn invite(
    Host(host): Host,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(Invitation { username }): Json<Invitation>,
) -> Result<StatusCode, ApiError> {
    if app.store.invite(id, username.trim(), Some(&host)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}

async fn uninvite(Host(host): Host, State(app): AppState, Path((id, user)): Path<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    if app.store.uninvite(id, user, Some(&host)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}

async fn get(Visitor { room, user, holder }: Visitor, State(app): AppState) -> Json<Value> {
    let (id, now) = (room.id, unix_now());
    let connection = app.signer.query(id, &holder.to_query(), now + CONNECTION_SECONDS);
    // SRS has the composite of a co-host room only as RTMP, which it does not play over WebRTC
    let whep = (room.mode == Mode::Standard).then(|| format!("/rtc/v1/whep/?app=live&stream={id}&{connection}"));
    Json(json!({
        "room": RoomSummary::new(room, user.as_ref(), &app.presence.count()),
        "playback": {
            "whep": whep,
            "flv": format!("/live/{id}.flv?{connection}"),
            "hls": app.signer.live(id, now + FILES_SECONDS),
        },
    }))
}
