//! Watching: addresses, lower qualities, which files are open to whom, and what players tell about the quality of a live stream.

mod players;
mod transcoder;

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    app::{App, AppState},
    auth::Visitor,
    error::ApiError,
    kit::{
        credential::{SignedFile, unix_now},
        stream::Stream,
    },
    modules::room::{Holder, Mode},
};
pub(crate) use players::Players;
pub(crate) use transcoder::run_ffmpeg;
pub use transcoder::{Transcoder, Transcoding};

/// HLS, replays and downloads are checked for every file, so this has to cover a whole show with breaks.
pub(crate) const FILES_SECONDS: u64 = 12 * 3600;
/// FLV and WHEP addresses are checked once, when the player connects.
const CONNECTION_SECONDS: u64 = 300;

/// Players report every 30 s, or a little later when the browser is busy.
const LONGEST_MS: u32 = 60_000;

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/rooms/{id}/playback", post(report)).route("/api/rooms/{id}/playback/{quality}", post(lower_quality))
}

pub(crate) fn internal_router() -> Router<Arc<App>> {
    Router::new().route("/authorize/files", get(authorize_files))
}

/// The addresses for watching a stream.
pub(crate) fn addresses(app: &App, stream: Stream, mode: Mode, holder: &Holder) -> Value {
    let (name, now) = (stream.app(), unix_now());
    let query = app.signer.query(stream, &holder.to_query(), now + CONNECTION_SECONDS);
    let connection = format!("{}{query}", stream.vhost_parameter());
    // SRS has the composite of a co-host room only as RTMP, which it plays over WebRTC only in the vhost of the lower qualities
    let has_whep = mode == Mode::Standard || stream.quality.is_some();
    json!({
        "whep": has_whep.then(|| format!("/rtc/v1/whep/?app={name}&stream={stream}&{connection}")),
        "flv": format!("/{name}/{stream}.flv?{connection}"),
        "hls": app.signer.live(stream, now + FILES_SECONDS),
    })
}

/// Gives the addresses of a lower quality once it plays.
async fn lower_quality(
    Visitor { room, holder, .. }: Visitor,
    State(app): AppState,
    Path((_, quality)): Path<(Uuid, u32)>,
) -> Result<Json<Value>, ApiError> {
    let stream = Stream { room: room.id, quality: Some(quality) };
    app.transcoder.start(&app.store, stream).await?;
    Ok(Json(addresses(&app, stream, room.mode, &holder)))
}

/// Tells the front whether the path of a file is signed and the viewer may still have it: the files of a room are for who may
/// enter it, and MP4 files only for who manages it.
async fn authorize_files(State(app): AppState, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    let path = headers.get("x-forwarded-uri").and_then(|v| v.to_str().ok()).unwrap_or_default();
    let Some(file) = app.signer.verify_file(path, unix_now()) else { return Ok(StatusCode::UNAUTHORIZED) };
    let room = app.store.room(file.room()).ok_or(ApiError::NO_ROOM)?;
    let owner = room.owner_id;
    if let SignedFile::Download { .. } = file {
        let user = Visitor::of(&app, &headers, room).await?.user.ok_or(ApiError::SIGNED_OUT)?;
        if !user.can_manage(owner) {
            return Err(ApiError::FORBIDDEN);
        }
    } else if room.admit(&Holder::default(), None).is_err() {
        // Open rooms do not need the cookies
        Visitor::of(&app, &headers, room).await?;
    }
    match file {
        SignedFile::Live(stream) => {
            app.transcoder.watched(stream);
        }
        SignedFile::Replay(_) => {}
        // Deleted ones close at once, before their files are gone
        SignedFile::Clip { room, id } | SignedFile::Download { room, id } => {
            app.store.media(room, id).await?.ok_or(ApiError::NO_REPLAY)?;
        }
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
