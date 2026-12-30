//! Pictures of live broadcasts without a cover, taken with FFmpeg while somebody looks at their rooms. They are only in
//! memory.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use axum::body::Bytes;
use tokio::{
    process::Command,
    sync::{Notify, Semaphore},
    task::spawn_blocking,
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::picture;
use crate::{
    error::ApiError,
    modules::{broadcast::Status, playback::run_ffmpeg, room::Room},
    servers::srs::{Delivery, MediaError, Segment},
    store::Store,
};

const INTERVAL: Duration = Duration::from_secs(1);
/// The media server keeps files of a broadcast for this long after its publisher left (`hls_dispose`), so a returning one
/// can find them.
const LEFTOVER: Duration = Duration::from_secs(15);

const INVALID_PICTURE: ApiError = ApiError::invalid("invalid_picture");

pub struct Taking {
    pub ffmpeg: PathBuf,
    /// From one picture of a room to the next.
    pub refresh: Duration,
    /// The oldest picture that anybody gets.
    pub max_age: Duration,
    /// For taking one.
    pub time_limit: Duration,
    /// How long it goes on after somebody asked for the room.
    pub keep: Duration,
}

pub struct Covers {
    settings: Taking,
    /// Live rooms without a cover that somebody asked for.
    asked: Mutex<HashMap<Uuid, Asked>>,
    wake: Notify,
    /// Large pictures take much memory, so only one is converted at a time.
    converting: Arc<Semaphore>,
}

struct Asked {
    last: Instant,
    /// When the next picture is due.
    next: Instant,
    picture: Option<Picture>,
}

#[derive(Clone)]
pub(super) struct Picture {
    pub version: Uuid,
    pub jpeg: Bytes,
    broadcast: Uuid,
    /// When it gets too old.
    until: Instant,
}

#[derive(Debug, thiserror::Error)]
enum TakeError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("FFmpeg: {0}")]
    Ffmpeg(#[from] std::io::Error),
    #[error("FFmpeg took too long")]
    Timeout,
    #[error("the segment has no picture")]
    Empty,
}

/// The broadcast whose picture stands for the room.
fn source(room: &Room) -> Option<Uuid> {
    room.broadcast_id.filter(|_| room.status == Some(Status::Live) && room.cover.is_none())
}

impl Covers {
    pub fn new(settings: Taking) -> Self {
        Self { settings, asked: Mutex::default(), wake: Notify::new(), converting: Arc::new(Semaphore::new(1)) }
    }

    fn asked(&self) -> MutexGuard<'_, HashMap<Uuid, Asked>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the JPEG of a cover from what a host sent.
    pub(super) async fn convert(&self, data: Bytes) -> Result<Vec<u8>, ApiError> {
        let turn = self.converting.clone().acquire_owned().await.map_err(|_| ApiError::INTERNAL)?;
        let converted = spawn_blocking(move || {
            let _turn = turn;
            picture::convert(&data)
        });
        // The decoder may also panic because of broken data
        converted.await.map_err(|_| INVALID_PICTURE)?.map_err(|_| INVALID_PICTURE)
    }

    /// The address of the current picture for somebody who sees the room, which also keeps pictures of its broadcast coming.
    pub(crate) fn address(&self, room: &Room) -> Option<String> {
        if source(room).is_some() {
            let now = Instant::now();
            let mut asked = self.asked();
            let is_new = !asked.contains_key(&room.id);
            asked.entry(room.id).or_insert(Asked { last: now, next: now, picture: None }).last = now;
            if is_new {
                self.wake.notify_one();
            }
        }
        let version = room.cover.or_else(|| self.picture(room).map(|picture| picture.version))?;
        Some(format!("/api/rooms/{}/cover?v={version}", room.id))
    }

    /// The picture of the broadcast that is live now, unless it is too old or the room has a cover.
    pub(super) fn picture(&self, room: &Room) -> Option<Picture> {
        let broadcast = source(room)?;
        let picture = self.asked().get(&room.id)?.picture.clone()?;
        (picture.broadcast == broadcast && Instant::now() < picture.until).then_some(picture)
    }

    /// Takes one picture after the other until `stop`.
    pub async fn run(&self, store: &Store, media: &impl Delivery, stop: &CancellationToken) {
        while !stop.is_cancelled() {
            let work = async {
                match self.next(store) {
                    Some((room, broadcast)) => self.refresh(media, room, broadcast).await,
                    None => drop(timeout(INTERVAL, self.wake.notified()).await),
                }
            };
            stop.run_until_cancelled(work).await;
        }
    }

    /// Forgets rooms that need no picture any more, and gives the one that waits the longest, with its broadcast.
    fn next(&self, store: &Store) -> Option<(Uuid, Uuid)> {
        let rooms = store.memory();
        let sources: HashMap<Uuid, Uuid> = rooms.iter().filter_map(|room| Some((room.id, source(room)?))).collect();
        let mut asked = self.asked();
        asked.retain(|room, asked| sources.contains_key(room) && asked.last.elapsed() < self.settings.keep);
        let (room, first) = asked.iter().min_by_key(|(_, asked)| asked.next)?;
        if first.next <= Instant::now() { Some((*room, *sources.get(room)?)) } else { None }
    }

    async fn refresh(&self, media: &impl Delivery, room: Uuid, broadcast: Uuid) {
        let (picture, pause) = match self.take(media, room, broadcast).await {
            Ok(Some(picture)) => (Some(picture), self.settings.refresh),
            // The first segment comes a few seconds after the broadcast went live
            Ok(None) => (None, INTERVAL),
            Err(error) => {
                tracing::warn!(%room, %error, "no picture of a live broadcast, will retry");
                (None, self.settings.refresh)
            }
        };
        if let Some(asked) = self.asked().get_mut(&room) {
            asked.next = Instant::now() + pause;
            // An older one stays until its time is over
            asked.picture = picture.or(asked.picture.take());
        }
    }

    /// Gives nothing while there is no segment that is new enough.
    async fn take(&self, media: &impl Delivery, room: Uuid, broadcast: Uuid) -> Result<Option<Picture>, TakeError> {
        let start = Instant::now();
        let Some(segment) = media.last_segment(room).await? else { return Ok(None) };
        // The keyframe at its start is older than the segment is long, and the next segment may be nearly complete
        let Some(rest) = self.settings.max_age.checked_sub(LEFTOVER + segment.duration * 2) else { return Ok(None) };
        let jpeg =
            timeout(self.settings.time_limit, run_ffmpeg(self.command(&segment))).await.map_err(|_| TakeError::Timeout)??;
        if jpeg.is_empty() {
            return Err(TakeError::Empty);
        }
        Ok(Some(Picture { version: Uuid::new_v4(), jpeg: jpeg.into(), broadcast, until: start + rest }))
    }

    /// Decodes only the first keyframe.
    fn command(&self, segment: &Segment) -> Command {
        let mut command = Command::new("nice");
        command.args(["-n", "10"]).arg(&self.settings.ffmpeg);
        command.args(["-nostdin", "-v", "error", "-threads", "1", "-skip_frame", "nokey"]);
        command.args(["-probesize", "500k", "-analyzeduration", "500k", "-i", &segment.url]);
        command.args(["-map", "0:v:0", "-frames:v", "1", "-filter_threads", "1", "-vf", "scale=480:-2"]);
        command.args(["-c:v", "mjpeg", "-threads", "1", "-q:v", "5", "-f", "mjpeg", "-"]);
        command
    }
}
