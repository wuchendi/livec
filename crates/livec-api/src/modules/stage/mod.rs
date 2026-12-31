//! The stage of a co-host broadcast: the streamer's decisions, and the seat of a guest.

mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{account::User, audit::Subject};
use crate::{
    app::{App, AppState},
    auth::{Host, Visitor},
    error::ApiError,
    servers::livekit::HOST,
};
pub(crate) use repo::take_seats;
pub use repo::{Accepted, Member};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms/{id}/stage", get(list_members).post(join_as_host))
        .route("/api/rooms/{id}/stage/seat", get(seat).post(request_seat).delete(leave))
        .route("/api/rooms/{id}/stage/members/{member}", delete(dismiss))
        .route("/api/rooms/{id}/stage/members/{member}/accept", post(accept))
        .route("/api/rooms/{id}/stage/members/{member}/mute", post(mute))
}

impl App {
    fn active_stage(&self, room: Uuid) -> Result<Uuid, ApiError> {
        self.store.room(room).ok_or(ApiError::NO_ROOM)?.stage().ok_or(ApiError::NO_BROADCAST)
    }
}

async fn join_as_host(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let token = app.stage.token(app.active_stage(id)?, HOST, &user.username)?;
    app.audit(&user, "stage.join", Subject::room(id)).await;
    Ok(Json(json!({ "url": app.stage_url, "token": token })))
}

async fn list_members(_: Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Value>>, ApiError> {
    let members = app.store.members(app.active_stage(id)?).await?;
    Ok(Json(members.into_iter().map(|m| json!({ "id": m.id, "name": m.name, "status": m.status })).collect()))
}

async fn accept(Host(user): Host, State(app): AppState, Path((id, member)): Path<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    match app.store.accept_member(app.active_stage(id)?, member, Some(&user)).await? {
        Accepted::Yes => Ok(StatusCode::NO_CONTENT),
        Accepted::StageFull => Err(ApiError::conflict("stage_full")),
        Accepted::NoSuchRequest => Err(ApiError::conflict("request_gone")),
    }
}

async fn dismiss(Host(user): Host, State(app): AppState, Path((id, member)): Path<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    if !app.store.dismiss_member(app.active_stage(id)?, member, Some(&user)).await? {
        return Err(ApiError::conflict("request_gone"));
    }
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn mute(Host(user): Host, State(app): AppState, Path((id, member)): Path<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    if !app.stage.mute(&app.active_stage(id)?.to_string(), &member.to_string()).await? {
        return Err(ApiError::conflict("no_microphone"));
    }
    app.audit(&user, "stage.mute", Subject::guest(member)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Asks the streamer for a seat.
async fn request_seat(user: User, Visitor { room, .. }: Visitor, State(app): AppState) -> Result<StatusCode, ApiError> {
    let stage = room.stage().ok_or(ApiError::NO_BROADCAST)?;
    if !app.seat_limit.allow(user.id) {
        return Err(ApiError::too_many("too_many_requests"));
    }
    app.store.request_seat(stage, user.id, Some(&user)).await?.ok_or(ApiError::conflict("too_many_requests"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tells the state of the user's latest request and, once accepted, how to join.
async fn seat(user: User, Visitor { room, .. }: Visitor, State(app): AppState) -> Result<Json<Value>, ApiError> {
    let stage = room.stage().ok_or(ApiError::NO_BROADCAST)?;
    let Some(member) = app.store.seat(stage, user.id).await? else { return Ok(Json(json!({ "status": null }))) };
    if member.status != "accepted" {
        return Ok(Json(json!({ "status": member.status })));
    }
    let token = app.stage.token(stage, &member.id.to_string(), &member.name)?;
    Ok(Json(json!({ "status": member.status, "url": app.stage_url, "token": token })))
}

/// Works also for those who may no longer enter.
async fn leave(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if app.store.leave_stage(app.active_stage(id)?, user.id, Some(&user)).await? {
        app.wake.notify_one();
    }
    Ok(StatusCode::NO_CONTENT)
}
