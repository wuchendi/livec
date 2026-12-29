//! The chat of a room.

mod presence;
mod repo;
mod service;

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{delete, get, put},
};
use futures_util::{Stream, StreamExt, stream};
use serde::Deserialize;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::account::User;
use crate::{
    app::{App, AppState},
    auth::Host,
    error::ApiError,
    kit::client::Client,
};
pub use presence::Presence;
pub use repo::{Message, MutedUser, Posted};
pub use service::{Chat, ChatEvent};

/// Clients reconnect afterwards, which checks their session again.
const CONNECTION: Duration = Duration::from_secs(300);
const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms/{id}/messages", get(follow).post(post_message))
        .route("/api/rooms/{id}/messages/{message}", delete(delete_message))
        .route("/api/rooms/{id}/mutes", get(list_muted))
        .route("/api/rooms/{id}/mutes/{user}", put(mute).delete(unmute))
}

#[derive(Deserialize)]
struct Guest {
    /// Fingerprint of the browser. Only for counting, because clients can send any.
    visitor: Option<Uuid>,
}

/// Sends the last messages, then every change.
async fn follow(
    user: Option<User>,
    State(app): AppState,
    Path(room): Path<Uuid>,
    Query(guest): Query<Guest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let owner = app.store.room(room).ok_or(ApiError::NO_ROOM)?.owner_id;
    let (person, place) = match (user, guest.visitor) {
        (Some(user), _) => (user.id, app.chat_limit.take(user.id)),
        (None, Some(visitor)) => (visitor, app.guest_limit.take(Client::current().network())),
        (None, None) => return Err(ApiError::SIGNED_OUT),
    };
    let place = place.ok_or(ApiError::too_many("too_many_connections"))?;
    let stay = (owner != Some(person)).then(|| app.presence.enter(room, person));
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
struct NewMessage {
    text: String,
}

async fn post_message(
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
async fn delete_message(user: User, State(app): AppState, Path((room, id)): Path<(Uuid, i64)>) -> Result<StatusCode, ApiError> {
    let is_host = user.can_manage(app.store.room(room).ok_or(ApiError::NO_ROOM)?.owner_id);
    let author = (!is_host).then_some(user.id);
    if !app.store.delete_message(room, id, author, Some(&user)).await? {
        return Err(ApiError::conflict("message_gone"));
    }
    app.store.chat().send(room, &ChatEvent::Delete { id });
    Ok(StatusCode::NO_CONTENT)
}

async fn list_muted(_: Host, State(app): AppState, Path(room): Path<Uuid>) -> Result<Json<Vec<MutedUser>>, ApiError> {
    Ok(Json(app.store.muted_users(room).await?))
}

async fn mute(Host(host): Host, State(app): AppState, Path((room, user)): Path<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    if app.store.mute_user(room, user, Some(&host)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}

async fn unmute(Host(host): Host, State(app): AppState, Path((room, user)): Path<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    if app.store.unmute_user(room, user, Some(&host)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}
