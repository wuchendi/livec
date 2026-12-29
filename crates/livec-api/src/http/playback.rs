//! What players tell about the quality of a live stream.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use uuid::Uuid;

use super::{AppState, error::ApiError};
use crate::accounts::User;

/// Players report every 30 s, or a little later when the browser is busy.
const LONGEST_MS: u32 = 60_000;

/// Covers the time since the last report.
#[derive(Deserialize)]
pub struct Report {
    playing_ms: u32,
    stalled_ms: u32,
    /// Only in the first report after the picture appeared.
    first_picture_ms: Option<u32>,
}

pub async fn report(
    _: User,
    State(app): AppState,
    Path(room): Path<Uuid>,
    Json(report): Json<Report>,
) -> Result<StatusCode, ApiError> {
    app.store.room(room).ok_or(ApiError::NO_ROOM)?;
    let is_possible = report.playing_ms.saturating_add(report.stalled_ms) <= LONGEST_MS;
    if !is_possible || report.first_picture_ms.is_some_and(|ms| ms > LONGEST_MS) {
        return Err(ApiError::invalid("invalid_report"));
    }
    let time = |ms: u32| Duration::from_millis(ms.into());
    app.metrics.played(time(report.playing_ms), time(report.stalled_ms), report.first_picture_ms.map(time));
    Ok(StatusCode::NO_CONTENT)
}
