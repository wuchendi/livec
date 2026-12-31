//! Meetings: a link that stays, and the sessions in which people meet there. Unlike rooms they are not in the memory copy.

mod dto;
mod repo;
mod service;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    account::{Role, User},
    audit::Subject,
    chat, report,
    room::valid_name,
};
use crate::{
    app::{App, AppState},
    auth::{Participant, Place, Streamer, guest_header, hash_entry_password},
    error::ApiError,
    kit::{client::Client, credential::random_secret},
    servers::livekit::{Stage, meeting_room},
};
use dto::{Entry, GuestName, MeetingChange, MeetingDetail, NewMeeting, SessionChange, SessionDetail};
use repo::{Meeting, MeetingEntry};
pub use service::Session;
pub(crate) use service::{check, take_stays};

const INVALID_PASSWORD: &str = "invalid_meeting_password";

pub(crate) fn router(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/meetings", get(list).post(create))
        .route("/api/meetings/{id}", get(detail).patch(update).delete(remove_meeting))
        .route("/api/meetings/{id}/guest", post(become_guest))
        .route("/api/meetings/{id}/enter", post(enter))
        .route("/api/meetings/{id}/stay", post(join).delete(leave))
        .route("/api/meetings/{id}/session", get(session).patch(change_session).delete(end))
        .route("/api/meetings/{id}/people/{user}", delete(remove_person))
        .route("/api/meetings/{id}/people/{user}/mute", post(mute))
        .route("/api/meetings/{id}/screen", put(claim_screen).delete(release_screen))
        .merge(chat::meeting_router())
        .merge(report::meeting_router())
        .route_layer(from_fn_with_state(app.clone(), check_offer))
}

/// People meet in the same server as on a stage.
async fn check_offer(State(app): AppState, request: Request, next: Next) -> Response {
    if app.has_cohost { next.run(request).await } else { ApiError::conflict("meetings_unavailable").into_response() }
}

async fn list(user: User, State(app): AppState) -> Result<Json<Vec<MeetingEntry>>, ApiError> {
    Ok(Json(app.store.meetings((user.role != Role::Admin).then_some(user.id)).await?))
}

async fn create(
    Streamer(user): Streamer,
    State(app): AppState,
    Json(new): Json<NewMeeting>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name = app.store.allowed(valid_name(&new.name)?).await?;
    let password_hash = hash_entry_password(new.password.as_deref(), INVALID_PASSWORD).await?;
    let id = app.store.create_meeting(&user, name, password_hash.as_deref()).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// Whoever has the link sees this, to enter a name.
async fn detail(
    participant: Option<Participant>,
    State(app): AppState,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<MeetingDetail>, ApiError> {
    let me = participant.map(|Participant(user)| user);
    let meeting = app.store.meeting(id, me.as_ref().map(|user| user.id)).await?.ok_or(ApiError::NO_MEETING)?;
    let can_manage = me.as_ref().is_some_and(|user| user.can_manage(meeting.creator_id));
    let may_enter = meeting.is_present || meeting.admits(me.as_ref(), |hash| app.has_pass(&headers, id, hash));
    Ok(Json(MeetingDetail::new(meeting, me, can_manage, !may_enter)))
}

async fn update(
    user: User,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<MeetingChange>,
) -> Result<StatusCode, ApiError> {
    // Before the work for a password
    app.managed_meeting(id, &user).await?;
    let name = change.name.as_deref().map(valid_name).transpose()?;
    if let Some(name) = name {
        app.store.allowed(name).await?;
    }
    let password_hash = match change.password {
        Some(password) => Some(hash_entry_password(password.as_deref(), INVALID_PASSWORD).await?),
        None => None,
    };
    app.store.update_meeting(id, name, password_hash.as_ref().map(Option::as_deref), &user).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_meeting(user: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    app.store.delete_meeting(id, &user).await?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

impl App {
    async fn managed_meeting(&self, id: Uuid, user: &User) -> Result<Meeting, ApiError> {
        let meeting = self.store.meeting(id, Some(user.id)).await?.ok_or(ApiError::NO_MEETING)?;
        if user.can_manage(meeting.creator_id) { Ok(meeting) } else { Err(ApiError::FORBIDDEN) }
    }
}

/// Lets somebody without an account take part under a name.
async fn become_guest(
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(GuestName { name }): Json<GuestName>,
) -> Result<impl IntoResponse, ApiError> {
    let name = name.trim();
    if !(1..=20).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ApiError::invalid("invalid_guest_name"));
    }
    let name = app.store.allowed(name).await?;
    if !app.name_limit.allow(Client::current().network()) {
        return Err(ApiError::too_many("too_many_requests"));
    }
    let token = random_secret();
    app.store.create_guest(id, name, &token).await?;
    Ok((StatusCode::NO_CONTENT, guest_header(id, &token)))
}

/// Exchanges the password of the meeting for a pass in a cookie.
async fn enter(
    Participant(user): Participant,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(entry): Json<Entry>,
) -> Result<impl IntoResponse, ApiError> {
    let meeting = app.store.meeting(id, Some(user.id)).await?.ok_or(ApiError::NO_MEETING)?;
    let pass = app.enter(Place::Meeting(id), meeting.password_hash.as_deref(), &entry.password, Some(&user)).await?;
    Ok((StatusCode::NO_CONTENT, pass))
}

async fn join(
    Participant(user): Participant,
    State(app): AppState,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    if !app.join_limit.allow(user.id) {
        return Err(ApiError::too_many("too_many_requests"));
    }
    let session = app.store.join_meeting(id, &user, |hash| app.has_pass(&headers, id, hash)).await?;
    let token = app.stage.meeting_token(session.id, &user, session.screen_id == Some(user.id))?;
    Ok(Json(json!({ "url": app.stage_url, "token": token })))
}

/// Works always, also for those who are not there.
async fn leave(Participant(user): Participant, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    app.store.leave_meeting(id, &user).await?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn session(
    Participant(user): Participant,
    State(app): AppState,
    Path(id): Path<Uuid>,
) -> Result<Json<SessionDetail>, ApiError> {
    Ok(Json(app.store.meeting_session(id, &user).await?.into()))
}

async fn change_session(
    Participant(user): Participant,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<SessionChange>,
) -> Result<StatusCode, ApiError> {
    app.store.change_session(id, &user, change.is_locked, change.host_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn end(Participant(user): Participant, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    app.store.end_session(id, &user).await?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_person(
    Participant(user): Participant,
    State(app): AppState,
    Path((id, person)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    app.store.remove_from_meeting(id, &user, person).await?;
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// People switch their microphone on again themselves.
async fn mute(
    Participant(user): Participant,
    State(app): AppState,
    Path((id, person)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let session = app.store.meeting_session(id, &user).await?;
    session.check_host(&user)?;
    let name = &session.person(person)?.name;
    if !app.stage.mute(&meeting_room(session.id), &person.to_string()).await? {
        return Err(ApiError::conflict("no_microphone"));
    }
    app.audit(&user, "meeting.mute", Subject::meeting(id).with(json!({ "user": name }))).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The right to share a screen is given at once, so that the browser can publish after the answer.
async fn claim_screen(
    Participant(user): Participant,
    State(app): AppState,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let session = app.store.claim_screen(id, &user).await?;
    if let Err(error) = app.stage.allow_screen(&meeting_room(session), &user.id.to_string(), true).await {
        app.store.release_screen(id, &user).await?;
        return Err(error.into());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn release_screen(
    Participant(user): Participant,
    State(app): AppState,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let released = app.store.release_screen(id, &user).await?;
    if let Some(session) = released
        && let Err(error) = app.stage.allow_screen(&meeting_room(session), &user.id.to_string(), false).await
    {
        tracing::warn!(%error, "the right to share a screen was not taken away, will retry");
        app.wake.notify_one();
    }
    Ok(StatusCode::NO_CONTENT)
}
