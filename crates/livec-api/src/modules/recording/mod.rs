//! Replays of ended broadcasts.

mod recorder;
mod repo;

use std::sync::Arc;

use axum::{Json, Router, extract::State, routing::get};
use serde_json::{Value, json};

use super::{account::User, playback::FILES_SECONDS};
use crate::{
    app::{App, AppState},
    auth::Visitor,
    error::ApiError,
    kit::credential::unix_now,
};
pub use recorder::{Recorder, RecorderError};
pub use repo::{ExpiredRecording, RawRoom, Recording, UnrecordedBroadcast};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/rooms/{id}/recordings", get(list))
}

async fn list(_: User, Visitor { room, .. }: Visitor, State(app): AppState) -> Result<Json<Vec<Value>>, ApiError> {
    let expires = unix_now() + FILES_SECONDS;
    let recordings = app.store.recordings(room.id).await?.into_iter().map(|r| {
        let url = r.duration_ms.map(|_| app.signer.replay(room.id, r.id, expires));
        json!({ "id": r.id, "started_ms": r.started_ms, "duration_ms": r.duration_ms, "url": url })
    });
    Ok(Json(recordings.collect()))
}
