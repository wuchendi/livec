//! Replays of ended broadcasts.

mod recorder;
mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::get,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{account::User, playback::FILES_SECONDS};
use crate::{
    app::{App, AppState},
    error::ApiError,
    kit::credential::unix_now,
};
pub use recorder::{Recorder, RecorderError};
pub use repo::{ExpiredRecording, RawRoom, Recording, UnrecordedBroadcast};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/rooms/{id}/recordings", get(list))
}

async fn list(_: User, State(app): AppState, Path(id): Path<Uuid>) -> Result<Json<Vec<Value>>, ApiError> {
    app.store.room(id).ok_or(ApiError::NO_ROOM)?;
    let expires = unix_now() + FILES_SECONDS;
    let recordings = app.store.recordings(id).await?.into_iter().map(|r| {
        let url = r.duration_ms.map(|_| app.signer.playlist("replay", r.id, expires));
        json!({ "id": r.id, "started_ms": r.started_ms, "duration_ms": r.duration_ms, "url": url })
    });
    Ok(Json(recordings.collect()))
}
