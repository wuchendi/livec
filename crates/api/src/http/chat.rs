//! Endpoints for the chat of a room.

use std::{convert::Infallible, time::Duration};

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::{Stream, StreamExt, stream};
use tokio::time::{Instant, timeout_at};

use super::*;
use crate::chat::{ChatEvent, MutedUser, Posted};

/// Clients reconnect afterwards, which checks their session again.
const CONNECTION: Duration = Duration::from_secs(300);
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// Sends the last messages, then every change.
pub(super) async fn follow(
    _: User,
    State(app): AppState,
    Path(room): Path<Uuid>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    app.store.room(room).await?.ok_or(ApiError::NotFound)?;
    // Listening before reading leaves no gap; clients ignore what they get twice
    let events = app.chat.subscribe();
    let history = ChatEvent::History { messages: app.store.messages(room).await? }.to_json();
    let end = Instant::now() + CONNECTION;
    // Ends as well for a client that is too slow, which then starts over
    let changes = stream::unfold(events, move |mut events| async move {
        loop {
            let (of, event) = timeout_at(end, events.recv()).await.ok()?.ok()?;
            if of == room {
                return Some((event, events));
            }
        }
    });
    let stream = stream::iter([history]).chain(changes).map(|json| Ok(Event::default().data(&*json)));
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)))
}

#[derive(Deserialize)]
pub(super) struct NewMessage {
    text: String,
}

pub(super) async fn post_message(
    user: User,
    State(app): AppState,
    Path(room): Path<Uuid>,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, ApiError> {
    let text = message.text.trim();
    if text.is_empty() || text.chars().count() > 200 {
        return Err(ApiError::Invalid("the message must have 1 to 200 characters"));
    }
    if !app.message_limit.allow(user.id) {
        return Err(ApiError::TooMany("you are writing too fast"));
    }
    match app.store.post_message(room, &user, text).await? {
        Posted::Yes(message) => app.chat.send(room, &ChatEvent::Message { message }),
        Posted::Muted => return Err(ApiError::Conflict("you are muted in this room")),
        Posted::NoBroadcast => return Err(ApiError::Conflict("the room has no active broadcast")),
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn delete_message(
    Host(host): Host,
    State(app): AppState,
    Path((room, id)): Path<(Uuid, i64)>,
) -> Result<StatusCode, ApiError> {
    let deleted = app.store.delete_message(room, id).await?;
    let (username, text) = deleted.ok_or(ApiError::Conflict("the message is already deleted"))?;
    app.chat.send(room, &ChatEvent::Delete { id });
    let detail = json!({ "user": username, "text": text });
    app.audit(&host, "message.delete", Subject { room: Some(room), detail: Some(detail), ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn list_muted(_: Host, State(app): AppState, Path(room): Path<Uuid>) -> Result<Json<Vec<MutedUser>>, ApiError> {
    Ok(Json(app.store.muted_users(room).await?))
}

pub(super) async fn mute(
    Host(host): Host,
    State(app): AppState,
    Path((room, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let username = app.store.mute_user(room, user).await?.ok_or(ApiError::NoUser)?;
    let detail = Some(json!({ "user": username }));
    app.audit(&host, "chat.mute", Subject { room: Some(room), detail, ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn unmute(
    Host(host): Host,
    State(app): AppState,
    Path((room, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let username = app.store.unmute_user(room, user).await?.ok_or(ApiError::NoUser)?;
    let detail = Some(json!({ "user": username }));
    app.audit(&host, "chat.unmute", Subject { room: Some(room), detail, ..Subject::default() }).await;
    Ok(StatusCode::NO_CONTENT)
}
