//! Endpoints for the chat of a room.

use std::{convert::Infallible, time::Duration};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::{Stream, StreamExt, stream};
use serde::Deserialize;
use serde_json::json;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::{AppState, auth::Host, error::ApiError};
use crate::{
    accounts::User,
    chat::{ChatEvent, MutedUser, Posted},
    store::Subject,
};

/// Clients reconnect afterwards, which checks their session again.
const CONNECTION: Duration = Duration::from_secs(300);
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// Sends the last messages, then every change.
pub async fn follow(
    user: User,
    State(app): AppState,
    Path(room): Path<Uuid>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let owner = app.store.room(room).ok_or(ApiError::NO_ROOM)?.owner_id;
    let place = app.chat_limit.take(user.id).ok_or(ApiError::too_many("too_many_connections"))?;
    let stay = (owner != Some(user.id)).then(|| app.presence.enter(room, user.id));
    // Listening before reading leaves no gap; clients ignore what they get twice
    let events = app.store.chat().subscribe();
    let history = ChatEvent::History { messages: app.store.messages(room).await? }.to_json();
    let end = Instant::now() + CONNECTION;
    // Ends as well for a client that is too slow, which then starts over
    let changes = stream::unfold((events, app.stop.clone(), (place, stay)), move |(mut events, stop, held)| async move {
        loop {
            let event = stop.run_until_cancelled(timeout_at(end, events.recv())).await?;
            let (of, event) = event.ok()?.ok()?;
            if of == room {
                return Some((event, (events, stop, held)));
            }
        }
    });
    let stream = stream::iter([history]).chain(changes).map(|json| Ok(Event::default().data(&*json)));
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)))
}

#[derive(Deserialize)]
pub struct NewMessage {
    text: String,
}

pub async fn post_message(
    user: User,
    State(app): AppState,
    Path(room): Path<Uuid>,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, ApiError> {
    let text = message.text.trim();
    if text.is_empty() || text.chars().count() > 200 {
        return Err(ApiError::invalid("invalid_message"));
    }
    let found = app.store.room(room).ok_or(ApiError::NO_ROOM)?;
    let pause = Duration::from_secs(found.chat_pause_seconds.unsigned_abs().into());
    if !pause.is_zero() && !user.can_manage(found.owner_id) && !app.message_pace.allow((room, user.id), pause) {
        return Err(ApiError::too_many("chat_pause"));
    }
    if !app.message_limit.allow(user.id) {
        return Err(ApiError::too_many("too_many_messages"));
    }
    match app.store.post_message(room, &user, text).await? {
        Posted::Yes(message) => app.store.chat().send(room, &ChatEvent::Message { message }),
        Posted::Muted => return Err(ApiError::conflict("muted")),
        Posted::NoRoom => return Err(ApiError::NO_ROOM),
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Hosts delete any message, everybody else takes back own ones.
pub async fn delete_message(
    user: User,
    State(app): AppState,
    Path((room, id)): Path<(Uuid, i64)>,
) -> Result<StatusCode, ApiError> {
    let is_host = user.can_manage(app.store.room(room).ok_or(ApiError::NO_ROOM)?.owner_id);
    let author = (!is_host).then_some(user.id);
    let deleted = app.store.delete_message(room, id, author).await?;
    let (username, text) = deleted.ok_or(ApiError::conflict("message_gone"))?;
    app.store.chat().send(room, &ChatEvent::Delete { id });
    app.audit(&user, "chat.delete_message", Subject::room(room).with(json!({ "user": username, "text": text }))).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_muted(_: Host, State(app): AppState, Path(room): Path<Uuid>) -> Result<Json<Vec<MutedUser>>, ApiError> {
    Ok(Json(app.store.muted_users(room).await?))
}

pub async fn mute(
    Host(host): Host,
    State(app): AppState,
    Path((room, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let username = app.store.mute_user(room, user).await?.ok_or(ApiError::NO_USER)?;
    app.audit(&host, "chat.mute", Subject::room(room).with(json!({ "user": username }))).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unmute(
    Host(host): Host,
    State(app): AppState,
    Path((room, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let username = app.store.unmute_user(room, user).await?.ok_or(ApiError::NO_USER)?;
    app.audit(&host, "chat.unmute", Subject::room(room).with(json!({ "user": username }))).await;
    Ok(StatusCode::NO_CONTENT)
}
