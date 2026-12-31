//! Tells people outside of the service about events, through channels that admins set up.

mod alertmanager;
mod browser;
mod event;
mod repo;
mod send;

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::sse::{Event as Line, KeepAlive, Sse},
    routing::{get, patch, post},
};
use futures_util::{Stream, future::join_all, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::hook::HookAuth;
use crate::{
    app::{App, AppState},
    auth::{Admin, Streamer},
    error::ApiError,
};
pub use alertmanager::Alertmanager;
use browser::Browser;
pub(crate) use event::duration_text;
pub use event::{Event, Notice, NoticeRoom};
use repo::PAGE;
pub use repo::{Channel, Delivery, Kind};
pub use send::Sender;
use send::webhook_url;

/// Clients reconnect afterwards, which checks their session again.
const CONNECTION: Duration = Duration::from_secs(300);
const KEEP_ALIVE: Duration = Duration::from_secs(15);
const MAX_CHANNELS: usize = 20;

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/notifications/events", get(follow))
        .route("/api/notifications/channels", get(list).post(create))
        .route("/api/notifications/channels/{id}", patch(update).delete(remove))
        .route("/api/notifications/channels/{id}/test", post(test))
        .route("/api/notifications/deliveries", get(deliveries))
}

pub(crate) fn internal_router() -> Router<Arc<App>> {
    Router::new().route("/hooks/alerts", post(take_alerts))
}

/// Delivers events until the service stops.
pub async fn run(app: &App) {
    let mut notices = app.store.notices();
    while let Some(notice) = app.stop.run_until_cancelled(notices.recv()).await {
        match notice {
            Ok(notice) => app.deliver(&notice).await,
            Err(error) => tracing::error!(%error, "notifications lost"),
        }
    }
}

impl App {
    /// Sends an event to all channels that want it.
    async fn deliver(&self, notice: &Notice) {
        let channels = match self.store.channels().await {
            Ok(channels) => channels,
            Err(error) => return tracing::error!(%error, "notification not sent"),
        };
        let wanted = channels.iter().filter(|channel| channel.is_active && channel.events.contains(&notice.event));
        join_all(wanted.map(|channel| self.send_through(channel, notice))).await;
    }

    async fn send_through(&self, channel: &Channel, notice: &Notice) -> Delivery {
        let delivery = self.sender.send(channel, notice).await;
        if let Err(error) = self.store.save_delivery(&delivery).await {
            tracing::error!(%error, "delivery not recorded");
        }
        delivery
    }
}

/// Never gives a secret.
fn shown(channel: Channel) -> Value {
    json!({
        "id": channel.id,
        "kind": channel.kind,
        "target": channel.target,
        "has_secret": channel.secret.is_some(),
        "events": channel.events,
        "is_active": channel.is_active,
    })
}

async fn list(_: Admin, State(app): AppState) -> Result<Json<Vec<Value>>, ApiError> {
    Ok(Json(app.store.channels().await?.into_iter().map(shown).collect()))
}

#[derive(Deserialize)]
struct NewChannel {
    kind: Kind,
    #[serde(default)]
    target: String,
    secret: Option<String>,
    events: Vec<Event>,
    is_active: bool,
}

async fn create(
    Admin(user): Admin,
    State(app): AppState,
    Json(new): Json<NewChannel>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if app.store.channels().await?.len() >= MAX_CHANNELS {
        return Err(ApiError::conflict("too_many_channels"));
    }
    let channel = checked(Channel {
        id: Uuid::new_v4(),
        kind: new.kind,
        target: new.target,
        secret: new.secret,
        events: new.events.into(),
        is_active: new.is_active,
    })?;
    app.store.save_channel(&channel, true, &user).await?;
    app.alertmanager.update(&app.store).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": channel.id }))))
}

/// Missing values stay the same; an empty secret deletes it.
#[derive(Deserialize)]
struct ChannelChange {
    target: Option<String>,
    secret: Option<String>,
    events: Option<Vec<Event>>,
    is_active: Option<bool>,
}

async fn update(
    Admin(user): Admin,
    State(app): AppState,
    Path(id): Path<Uuid>,
    Json(change): Json<ChannelChange>,
) -> Result<StatusCode, ApiError> {
    let old = find(&app, id).await?;
    // Otherwise an admin could read a stored key by sending it to an address of their own
    let is_moved = old.kind == Kind::Webhook && change.target.as_ref().is_some_and(|target| target.trim() != old.target);
    if is_moved && old.secret.is_some() && change.secret.is_none() {
        return Err(ApiError::invalid("key_required"));
    }
    let channel = checked(Channel {
        target: change.target.unwrap_or(old.target),
        secret: change.secret.or(old.secret),
        events: change.events.map_or(old.events, Into::into),
        is_active: change.is_active.unwrap_or(old.is_active),
        ..old
    })?;
    app.store.save_channel(&channel, false, &user).await?;
    app.alertmanager.update(&app.store).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn find(app: &App, id: Uuid) -> Result<Channel, ApiError> {
    app.store.channel(id).await?.ok_or(ApiError::Refused(StatusCode::NOT_FOUND, "channel_not_found"))
}

/// Refuses what cannot work, or would make Alertmanager refuse its configuration.
fn checked(channel: Channel) -> Result<Channel, ApiError> {
    let target = channel.target.trim().to_owned();
    let secret = channel.secret.map(|secret| secret.trim().to_owned()).filter(|secret| !secret.is_empty());
    if channel.events.is_empty() {
        return Err(ApiError::invalid("no_events"));
    }
    let (target, secret) = match channel.kind {
        Kind::Webhook => {
            let url = webhook_url(&target).filter(|_| target.len() <= 2000).ok_or(ApiError::invalid("invalid_url"))?;
            if secret.as_ref().is_some_and(|key| key.len() > 500 || !key.chars().all(|c| c.is_ascii_graphic())) {
                return Err(ApiError::invalid("invalid_key"));
            }
            (url.into(), secret)
        }
        Kind::Telegram => {
            if !secret.as_deref().is_some_and(is_token) {
                return Err(ApiError::invalid("invalid_token"));
            }
            let chat = target.parse::<i64>().ok().filter(|chat| *chat != 0).ok_or(ApiError::invalid("invalid_chat"))?;
            (chat.to_string(), secret)
        }
        Kind::Browser => (String::new(), None),
    };
    Ok(Channel { target, secret, ..channel })
}

/// Numbers, a colon and a secret, so it cannot change the address that it becomes a part of.
fn is_token(token: &str) -> bool {
    token.split_once(':').is_some_and(|(bot, secret)| {
        !bot.is_empty()
            && bot.chars().all(|c| c.is_ascii_digit())
            && (20..=100).contains(&secret.len())
            && secret.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
    })
}

async fn remove(Admin(user): Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    if app.store.delete_channel(id, &user).await? {
        app.alertmanager.update(&app.store).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Sends a message, also through a channel that is off, and tells how it went.
async fn test(_: Admin, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Delivery>, ApiError> {
    let channel = find(&app, id).await?;
    let notice = Notice::new(Event::Test, "收到这条消息，说明通知可以送达。".into());
    Ok(Json(app.send_through(&channel, &notice).await))
}

#[derive(Deserialize)]
struct DeliveriesQuery {
    #[serde(default)]
    page: u32,
}

async fn deliveries(_: Admin, State(app): AppState, Query(query): Query<DeliveriesQuery>) -> Result<Json<Value>, ApiError> {
    let (items, total) = app.store.deliveries(query.page).await?;
    Ok(Json(json!({ "items": items, "total": total, "page_size": PAGE })))
}

/// What the browser of a user shows.
async fn follow(Streamer(user): Streamer, State(app): AppState) -> Sse<impl Stream<Item = Result<Line, Infallible>>> {
    let end = Instant::now() + CONNECTION;
    let notices = stream::unfold((Browser::new(&app, user), app.stop.clone()), move |(mut browser, stop)| async move {
        let notice = stop.run_until_cancelled(timeout_at(end, browser.next())).await?.ok()??;
        let text = serde_json::to_string(&notice).unwrap_or_default();
        Some((Ok(Line::default().data(text)), (browser, stop)))
    });
    Sse::new(notices).keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
}

/// The part of a message of Alertmanager that matters here.
#[derive(Deserialize)]
struct AlertGroup {
    alerts: Vec<Alert>,
}

#[derive(Deserialize)]
struct Alert {
    status: String,
    annotations: Annotations,
}

#[derive(Deserialize)]
struct Annotations {
    summary: String,
}

async fn take_alerts(
    State(app): AppState,
    Query(auth): Query<HookAuth>,
    Json(group): Json<AlertGroup>,
) -> Result<StatusCode, ApiError> {
    auth.check(&app)?;
    for (status, event) in [("firing", Event::AlertFiring), ("resolved", Event::AlertResolved)] {
        let alerts = group.alerts.iter().filter(|alert| alert.status == status);
        let texts: Vec<&str> = alerts.map(|alert| alert.annotations.summary.as_str()).collect();
        if !texts.is_empty() {
            app.store.send_notice(Notice::new(event, texts.join("\n")));
        }
    }
    Ok(StatusCode::NO_CONTENT)
}
