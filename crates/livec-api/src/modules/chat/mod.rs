//! The chats of rooms and of the sessions of meetings. They differ only in who may enter, who is the host, and in the pause
//! between messages, which only rooms have.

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
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout_at},
};
use uuid::Uuid;

use super::{account::User, room::Holder};
use crate::{
    app::{App, AppState},
    auth::{Attendee, Host, Visitor},
    error::ApiError,
    kit::client::Client,
    store::{self, Store},
};
pub use presence::Presence;
pub use repo::{Message, MutedUser, Posted};
pub use service::{Chat, ChatEvent};

/// Clients reconnect afterwards, which checks their session again.
const CONNECTION: Duration = Duration::from_secs(300);
/// Pause before asking the database again whether somebody may stay.
const RETRY: Duration = Duration::from_secs(1);
const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms/{id}/messages", get(follow_room).post(post_in_room))
        .route("/api/rooms/{id}/messages/{message}", delete(delete_in_room))
        .route("/api/rooms/{id}/mutes", get(muted_in_room))
        .route("/api/rooms/{id}/mutes/{user}", put(mute_in_room).delete(unmute_in_room))
}

/// These belong behind the check that the installation offers meetings.
pub(crate) fn meeting_router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/meetings/{id}/messages", get(follow_meeting).post(post_in_meeting))
        .route("/api/meetings/{id}/messages/{message}", delete(delete_in_meeting))
        .route("/api/meetings/{id}/mutes", get(muted_in_meeting))
        .route("/api/meetings/{id}/mutes/{user}", put(mute_in_meeting).delete(unmute_in_meeting))
}

/// Somebody with an open connection, who has to leave when the rule changes.
enum Reader {
    /// Of a room.
    Visitor(Holder),
    /// A user in the session of a meeting.
    Attendee(Uuid),
}

impl Reader {
    /// Tells when to check again.
    fn changes(&self, store: &Store) -> watch::Receiver<()> {
        match self {
            Self::Visitor(_) => store.access_changes(),
            Self::Attendee(_) => store.stay_changes(),
        }
    }

    async fn may_stay(&self, store: &Store, chat: Uuid) -> store::Result<bool> {
        match self {
            Self::Visitor(holder) => store.admits(chat, holder).await,
            Self::Attendee(user) => store.is_in_session(chat, *user).await,
        }
    }
}

type Events<S> = Result<Sse<S>, ApiError>;

/// Sends the last messages, then every change, until the reader may not stay. Keeps `held` until the end.
async fn follow(
    app: Arc<App>,
    chat: Uuid,
    reader: Reader,
    held: impl Send + 'static,
) -> Events<impl Stream<Item = Result<Event, Infallible>>> {
    // Listening before reading leaves no gap; clients ignore what they get twice
    let events = app.store.chat().subscribe();
    let mut access = reader.changes(&app.store);
    // The rule may have changed since the reader was let in
    access.mark_changed();
    let history = ChatEvent::History { messages: app.store.messages(chat).await? }.to_json();
    let end = Instant::now() + CONNECTION;
    // Ends as well for a client that is too slow, which then starts over
    let changes =
        stream::unfold((events, access, app, reader, held), move |(mut events, mut access, app, reader, held)| async move {
            let next = async {
                loop {
                    tokio::select! {
                        biased;
                        _ = access.changed() => match reader.may_stay(&app.store, chat).await {
                            Ok(true) => {}
                            Ok(false) => return None,
                            Err(error) => {
                                tracing::warn!(%error, "access to a chat not checked, will retry");
                                sleep(RETRY).await;
                                access.mark_changed();
                            }
                        },
                        event = events.recv() => {
                            let (of, event) = event.ok()?;
                            if of == chat {
                                return Some(event);
                            }
                        }
                    }
                }
            };
            let event = app.stop.run_until_cancelled(timeout_at(end, next)).await?.ok()??;
            Some((event, (events, access, app, reader, held)))
        });
    let stream = stream::iter([history]).chain(changes).map(|json| Ok(Event::default().data(&*json)));
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE)))
}

const TOO_MANY_CONNECTIONS: ApiError = ApiError::too_many("too_many_connections");

#[derive(Deserialize)]
struct Guest {
    /// Fingerprint of the browser. Only for counting, because clients can send any.
    visitor: Option<Uuid>,
}

async fn follow_room(
    Visitor { room, user, holder }: Visitor,
    State(app): AppState,
    Query(guest): Query<Guest>,
) -> Events<impl Stream<Item = Result<Event, Infallible>>> {
    let (person, place) = match (user, guest.visitor) {
        (Some(user), _) => (user.id, app.chat_limit.take(user.id)),
        (None, Some(visitor)) => (visitor, app.guest_limit.take(Client::current().network())),
        (None, None) => return Err(ApiError::SIGNED_OUT),
    };
    let place = place.ok_or(TOO_MANY_CONNECTIONS)?;
    let stay = (room.owner_id != Some(person)).then(|| app.presence.enter(room.id, person));
    follow(app, room.id, Reader::Visitor(holder), (place, stay)).await
}

async fn follow_meeting(
    Attendee { user, session, .. }: Attendee,
    State(app): AppState,
) -> Events<impl Stream<Item = Result<Event, Infallible>>> {
    let place = app.chat_limit.take(user.id).ok_or(TOO_MANY_CONNECTIONS)?;
    follow(app, session.id, Reader::Attendee(user.id), place).await
}

#[derive(Deserialize)]
struct NewMessage {
    text: String,
}

/// Returns false when the chat has closed for the user in the meantime.
async fn post(app: &App, chat: Uuid, user: &User, message: &NewMessage, pause: Duration) -> Result<bool, ApiError> {
    let text = message.text.trim();
    if text.is_empty() || text.chars().count() > 200 {
        return Err(ApiError::invalid("invalid_message"));
    }
    let text = app.store.allowed(text).await;
    // A refused text counts for the limit, but the next one need not wait
    if text.is_ok() && !pause.is_zero() && !app.message_pace.allow((chat, user.id), pause) {
        return Err(ApiError::too_many("chat_pause"));
    }
    if !app.message_limit.allow(user.id) {
        return Err(ApiError::too_many("too_many_messages"));
    }
    match app.store.post_message(chat, user, text?).await? {
        Posted::Yes(message) => app.store.chat().send(chat, &ChatEvent::Message { message }),
        Posted::Muted => return Err(ApiError::conflict("muted")),
        Posted::Closed => return Ok(false),
    }
    Ok(true)
}

async fn post_in_room(
    user: User,
    Visitor { room, .. }: Visitor,
    State(app): AppState,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, ApiError> {
    let is_host = user.can_manage(room.owner_id);
    let pause = if is_host { 0 } else { room.chat_pause_seconds.unsigned_abs() };
    let is_posted = post(&app, room.id, &user, &message, Duration::from_secs(pause.into())).await?;
    if is_posted { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_ROOM) }
}

async fn post_in_meeting(
    Attendee { user, meeting, session }: Attendee,
    State(app): AppState,
    Json(message): Json<NewMessage>,
) -> Result<StatusCode, ApiError> {
    if post(&app, session.id, &user, &message, Duration::ZERO).await? {
        return Ok(StatusCode::NO_CONTENT);
    }
    // Tells why, unless the user is in the next session already
    app.store.meeting_session(meeting, &user).await?;
    Err(ApiError::conflict("meeting_ended"))
}

/// Hosts delete any message, everybody else takes back own ones.
async fn delete_message(app: &App, chat: Uuid, id: i64, user: &User, is_host: bool) -> Result<StatusCode, ApiError> {
    let author = (!is_host).then_some(user.id);
    if !app.store.delete_message(chat, id, author, Some(user)).await? {
        return Err(ApiError::conflict("message_gone"));
    }
    app.store.chat().send(chat, &ChatEvent::Delete { id });
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_in_room(
    user: User,
    Visitor { room, .. }: Visitor,
    State(app): AppState,
    Path((_, id)): Path<(Uuid, i64)>,
) -> Result<StatusCode, ApiError> {
    delete_message(&app, room.id, id, &user, user.can_manage(room.owner_id)).await
}

async fn delete_in_meeting(
    Attendee { user, session, .. }: Attendee,
    State(app): AppState,
    Path((_, id)): Path<(Uuid, i64)>,
) -> Result<StatusCode, ApiError> {
    delete_message(&app, session.id, id, &user, session.check_host(&user).is_ok()).await
}

async fn mute(app: &App, chat: Uuid, user: Uuid, host: &User) -> Result<StatusCode, ApiError> {
    if app.store.mute_user(chat, user, Some(host)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}

async fn unmute(app: &App, chat: Uuid, user: Uuid, host: &User) -> Result<StatusCode, ApiError> {
    if app.store.unmute_user(chat, user, Some(host)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_USER) }
}

async fn muted_in_room(_: Host, State(app): AppState, Path(room): Path<Uuid>) -> Result<Json<Vec<MutedUser>>, ApiError> {
    Ok(Json(app.store.muted_users(room).await?))
}

async fn mute_in_room(
    Host(host): Host,
    State(app): AppState,
    Path((room, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    mute(&app, room, user, &host).await
}

async fn unmute_in_room(
    Host(host): Host,
    State(app): AppState,
    Path((room, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    unmute(&app, room, user, &host).await
}

async fn muted_in_meeting(
    Attendee { user, session, .. }: Attendee,
    State(app): AppState,
) -> Result<Json<Vec<MutedUser>>, ApiError> {
    session.check_host(&user)?;
    Ok(Json(app.store.muted_users(session.id).await?))
}

async fn mute_in_meeting(
    Attendee { user: host, session, .. }: Attendee,
    State(app): AppState,
    Path((_, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    session.check_host(&host)?;
    mute(&app, session.id, user, &host).await
}

async fn unmute_in_meeting(
    Attendee { user: host, session, .. }: Attendee,
    State(app): AppState,
    Path((_, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    session.check_host(&host)?;
    unmute(&app, session.id, user, &host).await
}
