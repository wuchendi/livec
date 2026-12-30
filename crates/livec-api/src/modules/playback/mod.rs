//! Watching: which files are open to whom, and what players tell about the quality of a live stream.

mod players;

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;

use crate::{
    app::{App, AppState},
    auth::Visitor,
    error::ApiError,
    kit::credential::unix_now,
    modules::room::Holder,
};
pub(crate) use players::Players;

/// HLS and replays are checked for every file, so this has to cover a whole show with breaks.
pub(crate) const FILES_SECONDS: u64 = 12 * 3600;

/// Players report every 30 s, or a little later when the browser is busy.
const LONGEST_MS: u32 = 60_000;

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/rooms/{id}/playback", post(report))
}

pub(crate) fn internal_router() -> Router<Arc<App>> {
    Router::new().route("/authorize/files", get(authorize_files))
}

/// Tells the front whether the path of an HLS file is signed and the viewer may still enter the room.
async fn authorize_files(State(app): AppState, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    let path = headers.get("x-forwarded-uri").and_then(|v| v.to_str().ok()).unwrap_or_default();
    let Some(room) = app.signer.verify_file(path, unix_now()) else { return Ok(StatusCode::UNAUTHORIZED) };
    let room = app.store.room(room).ok_or(ApiError::NO_ROOM)?;
    // Open rooms do not need the cookies
    if room.admit(&Holder::default(), None).is_err() {
        Visitor::of(&app, &headers, room).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Covers the time since the last report.
#[derive(Deserialize)]
struct Report {
    playing_ms: u32,
    stalled_ms: u32,
    /// Only in the first report after the picture appeared.
    first_picture_ms: Option<u32>,
}

async fn report(_: Visitor, State(app): AppState, Json(report): Json<Report>) -> Result<StatusCode, ApiError> {
    let is_possible = report.playing_ms.saturating_add(report.stalled_ms) <= LONGEST_MS;
    if !is_possible || report.first_picture_ms.is_some_and(|ms| ms > LONGEST_MS) {
        return Err(ApiError::invalid("invalid_report"));
    }
    let time = |ms: u32| Duration::from_millis(ms.into());
    app.metrics.played(time(report.playing_ms), time(report.stalled_ms), report.first_picture_ms.map(time));
    Ok(StatusCode::NO_CONTENT)
}
