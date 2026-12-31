//! Turns the files that SRS records into replays, and deletes recordings that are no longer needed.
//!
//! SRS writes `raw/<room>/<start in ms>.flv`, with `.tmp` appended until the session ends. A replay is a directory
//! `ready/<broadcast>` with one HLS playlist. The exporter makes `clips` and `downloads` from replays.

use std::{
    collections::HashMap,
    fmt::Display,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use tokio::{fs, io, time::sleep};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    ExpiredRecording, UnrecordedBroadcast,
    conversion::{Conversion, Ffmpeg, Source, join, milliseconds, remove_output},
    files::{age, file_names, free_bytes, remove_directory, unless_missing},
};
use crate::{kit::credential::unix_now, store::Store};

const INTERVAL: Duration = Duration::from_secs(10);
/// An unfinished file that did not change for this long was left behind by a crash.
const ABANDONED_AFTER: Duration = Duration::from_secs(60);
/// Clocks of the database and the media server may differ by this much.
const CLOCK_SKEW_MS: i64 = 2000;
const GIVE_UP_AFTER_SECONDS: i64 = 3600;
/// Counts from when the MP4 file was made.
const KEEP_DOWNLOAD: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("a file could not be converted")]
    FailedPart,
    #[error("the disk is full")]
    DiskFull,
    #[error("the parts have different sound")]
    MixedSound,
}

pub struct Recorder {
    pub store: Store,
    pub directory: PathBuf,
    pub ffmpeg: PathBuf,
    pub keep_days: u16,
    /// For the conversion of one file.
    pub time_limit: Duration,
    /// Pause after a failed attempt for the same broadcast.
    pub retry_after: Duration,
    /// When the last attempt failed, for each broadcast that pauses.
    pub failures: Mutex<HashMap<Uuid, Instant>>,
}

struct Part {
    path: PathBuf,
    started_ms: i64,
    is_open: bool,
}

impl Recorder {
    /// Prepares replays and cleans up, independently of each other, until `stop`.
    pub async fn run(self, stop: CancellationToken) {
        let prepare = async {
            while !stop.is_cancelled() {
                if let Err(error) = self.prepare_replays(&stop).await {
                    tracing::warn!(%error, "replays not prepared");
                }
                stop.run_until_cancelled(sleep(INTERVAL)).await;
            }
        };
        let clean = async {
            while !stop.is_cancelled() {
                self.clean(&stop).await;
                stop.run_until_cancelled(sleep(INTERVAL)).await;
            }
        };
        tokio::join!(prepare, clean);
    }

    /// Prepares the replays of all ended broadcasts. `stop` cuts off a running conversion, but not what follows it.
    pub async fn prepare_replays(&self, stop: &CancellationToken) -> Result<(), RecorderError> {
        if let Err(error) = self.remove_leftovers().await {
            tracing::warn!(%error, "leftovers of deleted rooms not removed");
        }
        let broadcasts = self.store.unrecorded_broadcasts().await?;
        self.failures().retain(|id, failed_at| failed_at.elapsed() < self.retry_after && broadcasts.iter().any(|b| b.id == *id));
        for broadcast in broadcasts {
            if stop.is_cancelled() {
                break;
            }
            if self.failures().contains_key(&broadcast.id) {
                continue;
            }
            if let Err(error) = self.prepare(&broadcast, stop).await {
                tracing::warn!(%error, broadcast = %broadcast.id, "replay not prepared");
                // Its files would take space during the pause
                let work = self.ready(broadcast.id).with_extension("tmp");
                succeeded(&remove_directory(&work).await, work.display());
                self.failures().insert(broadcast.id, Instant::now());
            }
        }
        Ok(())
    }

    fn failures(&self) -> MutexGuard<'_, HashMap<Uuid, Instant>> {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Measures, deletes what is no longer needed, and tells whether everything succeeded. After `stop` it only finishes the
    /// recording or room that it is at.
    pub async fn clean(&self, stop: &CancellationToken) -> bool {
        let measured = self.measure().await;
        let complete = self.delete_unneeded(stop).await && measured;
        if complete {
            self.store.background.cleaned.set(unix_now());
        }
        complete
    }

    /// Counts the waiting replays and reads the free space.
    async fn measure(&self) -> bool {
        let background = &self.store.background;
        let waiting = self.store.unrecorded_broadcasts().await;
        if let Ok(broadcasts) = &waiting {
            background.replays_waiting.get_or_create(&[]).set(broadcasts.len() as u64);
        }
        let free = free_bytes(&self.directory).await;
        match &free {
            Ok(bytes) => {
                background.free_bytes.get_or_create(&[]).set(*bytes);
            }
            Err(_) => background.free_bytes.clear(),
        }
        succeeded(&waiting, "number of waiting replays") & succeeded(&free, "free space")
    }

    async fn delete_unneeded(&self, stop: &CancellationToken) -> bool {
        let expired = self.store.expired_recordings(self.keep_days).await;
        let mut complete = succeeded(&expired, "list of expired recordings");
        for recording in expired.unwrap_or_default() {
            if stop.is_cancelled() {
                return false;
            }
            complete &= succeeded(&self.delete_recording(&recording).await, format_args!("recording {}", recording.id));
        }
        if stop.is_cancelled() {
            return false;
        }
        complete &= succeeded(&self.store.delete_old_messages(self.keep_days).await, "old messages");
        complete &= succeeded(&self.store.delete_old_audit_entries().await, "old audit entries");
        complete &= succeeded(&self.store.delete_old_reports().await, "old reports");
        complete &= succeeded(&self.store.delete_old_deliveries().await, "old deliveries");
        complete &= succeeded(&self.store.delete_old_guests().await, "old guests");
        complete &= self.clean_made().await;
        self.clean_raw(stop).await && complete
    }

    async fn delete_recording(&self, recording: &ExpiredRecording) -> Result<(), RecorderError> {
        remove_directory(&self.ready(recording.id)).await?;
        Ok(self.store.recording_deleted(recording).await?)
    }

    /// Deletes clips and MP4 files that belong to nothing any more, and MP4 files after their time. Unfinished ones are left to
    /// the exporter.
    async fn clean_made(&self) -> bool {
        let mut complete = true;
        for name in ["clips", "downloads"] {
            let directory = self.directory.join(name);
            // Read before the rows, which are there before their files
            let names = file_names(&directory).await;
            complete &= succeeded(&names, directory.display());
            let files: Vec<(Uuid, PathBuf)> = names
                .unwrap_or_default()
                .iter()
                .filter_map(|name| Some((name.strip_suffix(".mp4").unwrap_or(name).parse().ok()?, directory.join(name))))
                .collect();
            if files.is_empty() {
                continue;
            }
            let ids: Vec<Uuid> = files.iter().map(|(id, _)| *id).collect();
            let existing = self.store.existing_media(&ids).await;
            if !succeeded(&existing, "clips and replays with files") {
                complete = false;
                continue;
            }
            let existing = existing.unwrap_or_default();
            for (id, path) in files {
                let result = if name == "clips" {
                    if existing.contains(&id) { Ok(()) } else { remove_directory(&path).await }
                } else {
                    match age(&path).await {
                        Ok(age) if existing.contains(&id) && age <= KEEP_DOWNLOAD => Ok(()),
                        Ok(_) => fs::remove_file(&path).await,
                        Err(error) => Err(error),
                    }
                };
                complete &= succeeded(&unless_missing(result), path.display());
            }
        }
        complete
    }

    /// Removes what ended attempts left for rooms that were deleted meanwhile. Must not run during an attempt.
    async fn remove_leftovers(&self) -> Result<(), RecorderError> {
        let names = file_names(&self.directory.join("ready")).await?;
        let ids: Vec<Uuid> = names.iter().filter_map(|n| n.strip_suffix(".tmp").unwrap_or(n).parse().ok()).collect();
        if ids.is_empty() {
            return Ok(());
        }
        for id in self.store.abandoned_broadcasts(&ids).await? {
            let target = self.ready(id);
            for directory in [target.with_extension("tmp"), target] {
                succeeded(&remove_directory(&directory).await, directory.display());
            }
        }
        Ok(())
    }

    fn ready(&self, broadcast: Uuid) -> PathBuf {
        self.directory.join("ready").join(broadcast.to_string())
    }

    async fn prepare(&self, broadcast: &UnrecordedBroadcast, stop: &CancellationToken) -> Result<(), RecorderError> {
        let mut parts = read_parts(&self.directory.join("raw").join(broadcast.room_id.to_string())).await?;
        parts.retain(|p| p.started_ms >= broadcast.created_ms - CLOCK_SKEW_MS && p.started_ms <= broadcast.ended_ms);
        if parts.iter().any(|p| p.is_open) {
            return Ok(());
        }
        let is_late = broadcast.seconds_since_end > GIVE_UP_AFTER_SECONDS;
        let target = self.ready(broadcast.id);
        let work = target.with_extension("tmp");
        // An earlier attempt may have left both
        remove_directory(&work).await?;
        remove_directory(&target).await?;
        fs::create_dir_all(&work).await?;

        let ffmpeg = Ffmpeg { program: &self.ffmpeg, time_limit: self.time_limit };
        let mut converted = Vec::new();
        let mut playlists = Vec::new();
        let mut missing_parts = 0;
        for (index, part) in parts.iter().enumerate() {
            match ffmpeg.convert(Source::Recorded(&part.path), &work, index, stop).await? {
                Conversion::CutOff => return Ok(()),
                Conversion::Failed => {
                    self.store.background.replay_failures.inc();
                    if !is_late {
                        return Err(RecorderError::FailedPart);
                    }
                    missing_parts += 1;
                }
                Conversion::Done(segments) if segments.is_empty() => {
                    tracing::warn!(file = %part.path.display(), "recorded file has nothing playable");
                }
                Conversion::Done(segments) => {
                    converted.push(&part.path);
                    playlists.push(segments);
                    continue;
                }
            }
            remove_output(&work, index).await?;
        }
        if playlists.is_empty() {
            remove_directory(&work).await?;
            if is_late {
                // The files may be missing because the room was deleted a moment ago
                if self.store.raw_rooms(&[broadcast.room_id]).await?.iter().any(|room| room.is_deleted) {
                    return Ok(());
                }
                tracing::warn!(broadcast = %broadcast.id, "broadcast has no recording");
                self.store.save_recording(broadcast, None, missing_parts).await?;
            }
            return Ok(());
        }
        fs::write(work.join("index.m3u8"), join(&playlists)).await?;
        fs::rename(&work, &target).await?;

        let seconds: f64 = playlists.iter().flatten().map(|s| s.seconds).sum();
        self.store.save_recording(broadcast, Some(milliseconds(seconds)), missing_parts).await?;
        for path in converted {
            unless_missing(fs::remove_file(path).await)?;
        }
        tracing::info!(broadcast = %broadcast.id, parts = playlists.len(), missing_parts, seconds, "replay ready");
        Ok(())
    }

    /// Deletes recorded files of deleted rooms, and files that no replay used within the retention period, except in rooms
    /// with a broadcast that still needs its files.
    async fn clean_raw(&self, stop: &CancellationToken) -> bool {
        let raw = self.directory.join("raw");
        let names = file_names(&raw).await;
        let mut complete = succeeded(&names, raw.display());
        let rooms: Vec<Uuid> = names.unwrap_or_default().iter().filter_map(|n| n.parse().ok()).collect();
        if rooms.is_empty() {
            return complete;
        }
        let states = self.store.raw_rooms(&rooms).await;
        if !succeeded(&states, "rooms with recorded files") {
            return false;
        }
        let states = states.unwrap_or_default();
        for room in rooms {
            if stop.is_cancelled() {
                return false;
            }
            let directory = raw.join(room.to_string());
            let state = states.iter().find(|state| state.id == room);
            if state.is_some_and(|state| state.is_deleted) {
                complete &= succeeded(&remove_directory(&directory).await, directory.display());
            } else if !state.is_some_and(|state| state.is_needed) {
                complete &= self.clean_room(&directory).await;
            }
        }
        complete
    }

    /// Deletes the files of a room that are older than the retention period.
    async fn clean_room(&self, directory: &Path) -> bool {
        let retention = Duration::from_secs(u64::from(self.keep_days) * 86400);
        let names = file_names(directory).await;
        let mut complete = succeeded(&names, directory.display());
        for name in names.unwrap_or_default() {
            let path = directory.join(name);
            let result = match age(&path).await {
                Ok(age) if age <= retention => Ok(()),
                Ok(_) => fs::remove_file(&path).await,
                Err(error) => Err(error),
            };
            complete &= succeeded(&unless_missing(result), path.display());
        }
        complete
    }
}

/// Logs a failure of the cleanup, and tells whether there was none.
fn succeeded<T, E: Display>(result: &Result<T, E>, subject: impl Display) -> bool {
    if let Err(error) = result {
        tracing::warn!(%error, %subject, "cleanup incomplete");
    }
    result.is_ok()
}

/// Lists the files of a room by start time.
async fn read_parts(directory: &Path) -> Result<Vec<Part>, RecorderError> {
    let mut parts = Vec::new();
    for name in file_names(directory).await? {
        let (stem, is_unfinished) = name.strip_suffix(".tmp").map_or((name.as_str(), false), |stem| (stem, true));
        let Some(started_ms) = stem.strip_suffix(".flv").and_then(|s| s.parse().ok()) else { continue };
        let path = directory.join(&name);
        let is_open = is_unfinished
            && match age(&path).await {
                // Renamed or deleted since it was listed, so the list is out of date
                Err(error) if error.kind() == io::ErrorKind::NotFound => true,
                age => age? < ABANDONED_AFTER,
            };
        parts.push(Part { path, started_ms, is_open });
    }
    parts.sort_by_key(|p| p.started_ms);
    Ok(parts)
}
