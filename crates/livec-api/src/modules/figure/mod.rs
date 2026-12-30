//! How many people watched a broadcast, and for how long.

mod repo;

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use super::broadcast::Status;
use crate::{
    app::{App, AppState},
    auth::Host,
    error::ApiError,
    kit::credential::unix_ms,
    store::Store,
};
pub use repo::{BroadcastFigures, Course};

const INTERVAL: Duration = Duration::from_secs(5);
/// A crash loses at most this much.
const STORE_EVERY: Duration = Duration::from_secs(60);

/// What was counted and is not stored yet.
#[derive(Default)]
pub(crate) struct Figures {
    /// By broadcast and minute, sorted so that statements at the same time lock rows in the same order.
    minutes: BTreeMap<(Uuid, i32), Minute>,
    /// When the broadcasts were counted that were live at the last look.
    counted: HashMap<Uuid, i64>,
}

#[derive(Default)]
struct Minute {
    peak: i32,
    watched_ms: i64,
}

impl Minute {
    fn add(&mut self, other: &Self) {
        self.peak = self.peak.max(other.peak);
        self.watched_ms += other.watched_ms;
    }
}

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/rooms/{id}/figures", get(list)).route("/api/rooms/{id}/figures/{broadcast}", get(course))
}

async fn list(_: Host, State(app): AppState, Path(room): Path<Uuid>) -> Result<Json<Vec<BroadcastFigures>>, ApiError> {
    Ok(Json(app.store.broadcast_figures(room, None).await?))
}

async fn course(_: Host, State(app): AppState, Path((room, broadcast)): Path<(Uuid, Uuid)>) -> Result<Json<Course>, ApiError> {
    Ok(Json(app.store.course(room, broadcast).await?.ok_or(ApiError::UNKNOWN_BROADCAST)?))
}

/// Counts until the service stops, and then stores the rest.
pub async fn run(app: &App) {
    let count = || app.store.count_people(&app.presence.count(), unix_ms());
    let mut stored = Instant::now();
    while app.stop.run_until_cancelled(sleep(INTERVAL)).await.is_some() {
        count();
        if stored.elapsed() >= STORE_EVERY {
            stored = Instant::now();
            app.store.store_figures().await;
        }
    }
    count();
    app.store.store_figures().await;
}

impl Store {
    /// Takes the people online by room at a time. Those of a live broadcast have watched since the last look, when it was
    /// live too.
    pub fn count_people(&self, online: &HashMap<Uuid, usize>, now_ms: i64) {
        let rooms = self.memory();
        let mut figures = self.figures();
        let before = std::mem::take(&mut figures.counted);
        for room in rooms.iter().filter(|room| room.is_active()) {
            let Some((broadcast, live_ms)) = room.broadcast_id.zip(room.live_ms) else { continue };
            let people = online.get(&room.id).map_or(0, |people| i32::try_from(*people).unwrap_or(i32::MAX));
            let mut watched_ms = 0;
            if room.status == Some(Status::Live) {
                let since = before.get(&broadcast).copied().unwrap_or(now_ms);
                watched_ms = i64::from(people) * (now_ms - since).max(0);
                figures.counted.insert(broadcast, now_ms);
            }
            let minute = i32::try_from((now_ms - live_ms).max(0) / 60_000).unwrap_or(i32::MAX);
            figures.minutes.entry((broadcast, minute)).or_default().add(&Minute { peak: people, watched_ms });
        }
    }

    /// Stores what was counted. After a failure it is kept for the next time.
    pub async fn store_figures(&self) {
        let minutes = std::mem::take(&mut self.figures().minutes);
        if minutes.is_empty() {
            return;
        }
        if let Err(error) = self.add_minutes(&minutes).await {
            tracing::warn!(%error, "figures not stored, will retry");
            let mut figures = self.figures();
            for (key, minute) in &minutes {
                figures.minutes.entry(*key).or_default().add(minute);
            }
        }
    }
}
