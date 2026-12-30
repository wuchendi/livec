//! Replays of ended broadcasts, their clips, and both as MP4 files.

mod conversion;
mod exporter;
mod files;
mod mp4;
mod recorder;
mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{account::User, playback::FILES_SECONDS};
use crate::{
    app::{App, AppState},
    auth::{Host, Visitor},
    error::ApiError,
    kit::credential::unix_now,
};
pub use exporter::{Exporter, Exporting, FileState};
pub use recorder::{Recorder, RecorderError};
pub use repo::{Clip, ExpiredRecording, Media, NewClip, Range, RawRoom, Recording, UnrecordedBroadcast, WaitingClip};

const SHORTEST_CLIP_MS: i64 = 2000;

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms/{id}/recordings", get(list))
        .route("/api/rooms/{id}/recordings/{media}/clips", post(create_clip))
        .route("/api/rooms/{id}/recordings/{media}/file", get(replay_file).post(make_replay_file))
        .route("/api/rooms/{id}/clips/{media}", patch(rename_clip).delete(delete_clip))
        .route("/api/rooms/{id}/clips/{media}/file", get(clip_file).post(make_clip_file))
}

/// Clips that wait or failed are only for those who manage the room.
async fn list(user: User, Visitor { room, .. }: Visitor, State(app): AppState) -> Result<Json<Vec<Value>>, ApiError> {
    let (expires, can_manage) = (unix_now() + FILES_SECONDS, user.can_manage(room.owner_id));
    let clip = |clip: Clip| {
        let state = match clip.duration_ms {
            Some(_) => "ready",
            None if clip.is_failed => "failed",
            None => "preparing",
        };
        let url = clip.duration_ms.map(|_| app.signer.clip(room.id, clip.id, expires));
        json!({
            "id": clip.id, "name": clip.name, "start_ms": clip.start_ms, "duration_ms": clip.duration_ms, "url": url, "state": state,
        })
    };
    let recordings = app.store.recordings(room.id).await?.into_iter().map(|r| {
        let url = r.duration_ms.map(|_| app.signer.replay(room.id, r.id, expires));
        let clips: Vec<Value> = r.clips.into_iter().filter(|c| can_manage || c.duration_ms.is_some()).map(clip).collect();
        json!({ "id": r.id, "started_ms": r.started_ms, "duration_ms": r.duration_ms, "url": url, "clips": clips })
    });
    Ok(Json(recordings.collect()))
}

#[derive(Deserialize)]
struct ClipRequest {
    name: String,
    start_ms: i64,
    end_ms: i64,
}

#[derive(Deserialize)]
struct ClipName {
    name: String,
}

async fn create_clip(
    Host(user): Host,
    State(app): AppState,
    Path((room, replay)): Path<(Uuid, Uuid)>,
    Json(clip): Json<ClipRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name = valid_name(&app, &clip.name).await?;
    let recordings = app.store.recordings(room).await?;
    let duration = recordings.iter().find(|r| r.id == replay).and_then(|r| r.duration_ms).ok_or(ApiError::NO_REPLAY)?;
    let range = Range { start_ms: clip.start_ms, end_ms: clip.end_ms };
    if range.start_ms < 0 || range.end_ms > duration || range.start_ms > range.end_ms {
        return Err(ApiError::invalid("invalid_range"));
    }
    if range.end_ms - range.start_ms < SHORTEST_CLIP_MS {
        return Err(ApiError::invalid("clip_too_short"));
    }
    app.exporter.check_space(replay, range).await?;
    match app.store.create_clip(room, replay, name, range, Some(&user)).await? {
        NewClip::Added(id) => {
            app.exporter.wake();
            Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
        }
        NewClip::NoReplay => Err(ApiError::NO_REPLAY),
        NewClip::TooMany => Err(ApiError::conflict("too_many_clips")),
        NewClip::Busy => Err(ApiError::conflict("clips_waiting")),
    }
}

async fn valid_name<'a>(app: &App, name: &'a str) -> Result<&'a str, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::invalid("invalid_name"));
    }
    app.store.allowed(name).await
}

async fn rename_clip(
    Host(user): Host,
    State(app): AppState,
    Path((room, clip)): Path<(Uuid, Uuid)>,
    Json(ClipName { name }): Json<ClipName>,
) -> Result<StatusCode, ApiError> {
    let name = valid_name(&app, &name).await?;
    changed(app.store.rename_clip(room, clip, name, Some(&user)).await?)
}

async fn delete_clip(
    Host(user): Host,
    State(app): AppState,
    Path((room, clip)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    changed(app.store.delete_clip(room, clip, Some(&user)).await?)
}

fn changed(is_found: bool) -> Result<StatusCode, ApiError> {
    if is_found { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_CLIP) }
}

async fn find_replay(app: &App, room: Uuid, id: Uuid) -> Result<Media, ApiError> {
    app.store.media(room, id).await?.filter(|media| matches!(media, Media::Replay(_))).ok_or(ApiError::NO_REPLAY)
}

async fn find_clip(app: &App, room: Uuid, id: Uuid) -> Result<Media, ApiError> {
    app.store.media(room, id).await?.filter(|media| matches!(media, Media::Clip(_))).ok_or(ApiError::NO_CLIP)
}

async fn replay_file(_: Host, State(app): AppState, Path((room, id)): Path<(Uuid, Uuid)>) -> Result<Json<Value>, ApiError> {
    let state = app.exporter.file_state(find_replay(&app, room, id).await?).await?;
    Ok(file_answer(&app, room, id, &state))
}

async fn make_replay_file(_: Host, State(app): AppState, Path((room, id)): Path<(Uuid, Uuid)>) -> Result<Json<Value>, ApiError> {
    let state = app.exporter.request_file(find_replay(&app, room, id).await?).await?;
    Ok(file_answer(&app, room, id, &state))
}

async fn clip_file(_: Host, State(app): AppState, Path((room, id)): Path<(Uuid, Uuid)>) -> Result<Json<Value>, ApiError> {
    let state = app.exporter.file_state(find_clip(&app, room, id).await?).await?;
    Ok(file_answer(&app, room, id, &state))
}

async fn make_clip_file(_: Host, State(app): AppState, Path((room, id)): Path<(Uuid, Uuid)>) -> Result<Json<Value>, ApiError> {
    let state = app.exporter.request_file(find_clip(&app, room, id).await?).await?;
    Ok(file_answer(&app, room, id, &state))
}

fn file_answer(app: &App, room: Uuid, id: Uuid, state: &FileState) -> Json<Value> {
    Json(match state {
        FileState::None => json!({ "state": "none" }),
        FileState::Preparing => json!({ "state": "preparing" }),
        FileState::Failed(code) => json!({ "state": "failed", "code": code }),
        FileState::Ready(bytes) => {
            let url = app.signer.download(room, id, unix_now() + FILES_SECONDS);
            json!({ "state": "ready", "url": url, "bytes": bytes })
        }
    })
}
