//! The stage of a co-host broadcast: the streamer's decisions, and the seat of a guest.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{App, AppState, auth::Host, error::ApiError};
use crate::{
    accounts::User,
    stage::HOST,
    store::{Accepted, Subject},
};

impl App {
    fn active_stage(&self, room: Uuid) -> Result<Uuid, ApiError> {
        self.store.room(room).ok_or(ApiError::NO_ROOM)?.stage().ok_or(ApiError::NO_BROADCAST)
    }
}

pub async fn join_as_host(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let token = app.stage.token(app.active_stage(id)?, HOST, &user.username)?;
    app.audit(&user, "stage.join", Subject::room(id)).await;
    Ok(Json(json!({ "url": app.stage_url, "token": token })))
}

pub async fn list_members(_: Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Value>>, ApiError> {
    let members = app.store.members(app.active_stage(id)?).await?;
    Ok(Json(members.into_iter().map(|m| json!({ "id": m.id, "name": m.name, "status": m.status })).collect()))
}

pub async fn accept(
    Host(user): Host,
    State(app): AppState,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    match app.store.accept_member(app.active_stage(id)?, member, Some(&user)).await? {
        Accepted::Yes => Ok(StatusCode::NO_CONTENT),
        Accepted::StageFull => Err(ApiError::conflict("stage_full")),
        Accepted::NoSuchRequest => Err(ApiError::conflict("request_gone")),
    }
}

pub async fn dismiss(
    Host(user): Host,
    State(app): AppState,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    if !app.store.dismiss_member(app.active_stage(id)?, member, Some(&user)).await? {
        return Err(ApiError::conflict("request_gone"));
    }
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

pub async fn mute(
    Host(user): Host,
    State(app): AppState,
    Path((id, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    if !app.stage.mute(app.active_stage(id)?, &member.to_string()).await? {
        return Err(ApiError::conflict("no_microphone"));
    }
    app.audit(&user, "stage.mute", Subject::guest(member)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Asks the streamer for a seat.
pub async fn request_seat(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let stage = app.active_stage(id)?;
    if !app.seat_limit.allow(user.id) {
        return Err(ApiError::too_many("too_many_requests"));
    }
    app.store.request_seat(stage, user.id, Some(&user)).await?.ok_or(ApiError::conflict("too_many_requests"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tells the state of the user's latest request and, once accepted, how to join.
pub async fn seat(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let stage = app.active_stage(id)?;
    let Some(member) = app.store.seat(stage, user.id).await? else { return Ok(Json(json!({ "status": null }))) };
    if member.status != "accepted" {
        return Ok(Json(json!({ "status": member.status })));
    }
    let token = app.stage.token(stage, &member.id.to_string(), &member.name)?;
    Ok(Json(json!({ "status": member.status, "url": app.stage_url, "token": token })))
}

pub async fn leave(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if app.store.leave_stage(app.active_stage(id)?, user.id, Some(&user)).await? {
        app.wake.notify_one();
    }
    Ok(StatusCode::NO_CONTENT)
}
