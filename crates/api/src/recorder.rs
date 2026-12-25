//! Turns the files that SRS records into replays, and deletes recordings that are no longer needed.
//!
//! SRS writes `raw/<room>/<start in ms>.flv`, with `.tmp` appended until the session ends. A replay is a directory
//! `ready/<broadcast>` with one HLS playlist.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use tokio::{fs, io, process::Command, time::sleep};
use uuid::Uuid;

use crate::store::{Store, UnrecordedBroadcast};

const INTERVAL: Duration = Duration::from_secs(10);
/// An unfinished file that did not change for this long was left behind by a crash.
const ABANDONED_AFTER: Duration = Duration::from_secs(60);
/// Clocks of the database and the media server may differ by this much.
const CLOCK_SKEW_MS: i64 = 2000;
const GIVE_UP_AFTER_SECONDS: i64 = 3600;

#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct Recorder {
    pub store: Store,
    pub directory: PathBuf,
    pub ffmpeg: PathBuf,
    pub keep_days: u16,
}

struct Part {
    path: PathBuf,
    started_ms: i64,
    is_open: bool,
}

struct Segment {
    seconds: f64,
    /// The `EXTINF` line and the file name.
    lines: [String; 2],
}

impl Recorder {
    pub async fn run(self) {
        loop {
            if let Err(error) = self.round().await {
                tracing::warn!(%error, "recorder round incomplete");
            }
            sleep(INTERVAL).await;
        }
    }

    pub async fn round(&self) -> Result<(), RecorderError> {
        for broadcast in self.store.unrecorded_broadcasts().await? {
            if let Err(error) = self.prepare(&broadcast).await {
                tracing::warn!(%error, broadcast = %broadcast.id, "replay not prepared");
            }
        }
        for broadcast in self.store.expired_recordings(self.keep_days).await? {
            remove_directory(&self.ready(broadcast)).await?;
            self.store.recording_deleted(broadcast).await?;
        }
        self.store.delete_old_messages(self.keep_days).await?;
        self.clean_raw().await
    }

    fn ready(&self, broadcast: Uuid) -> PathBuf {
        self.directory.join("ready").join(broadcast.to_string())
    }

    async fn prepare(&self, broadcast: &UnrecordedBroadcast) -> Result<(), RecorderError> {
        let mut parts = read_parts(&self.directory.join("raw").join(broadcast.room_id.to_string())).await?;
        parts.retain(|p| p.started_ms >= broadcast.created_ms - CLOCK_SKEW_MS && p.started_ms <= broadcast.ended_ms);
        if parts.iter().any(|p| p.is_open) {
            return Ok(());
        }
        let target = self.ready(broadcast.id);
        let work = target.with_extension("tmp");
        remove_directory(&work).await?;
        fs::create_dir_all(&work).await?;

        let mut converted = Vec::new();
        let mut playlists = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let segments = self.convert(&part.path, &work, index).await?;
            if segments.is_empty() {
                tracing::warn!(file = %part.path.display(), "recorded file is not usable");
                continue;
            }
            converted.push(&part.path);
            playlists.push(segments);
        }
        if playlists.is_empty() {
            remove_directory(&work).await?;
            if broadcast.seconds_since_end > GIVE_UP_AFTER_SECONDS {
                tracing::warn!(broadcast = %broadcast.id, "broadcast has no recording");
                self.store.save_recording(broadcast.id, "failed", 0, 0).await?;
            }
            return Ok(());
        }
        fs::write(work.join("index.m3u8"), join(&playlists)).await?;
        let size = directory_size(&work).await?;
        remove_directory(&target).await?;
        fs::rename(&work, &target).await?;

        let seconds: f64 = playlists.iter().flatten().map(|s| s.seconds).sum();
        self.store.save_recording(broadcast.id, "ready", milliseconds(seconds), size).await?;
        for path in converted {
            fs::remove_file(path).await?;
        }
        tracing::info!(broadcast = %broadcast.id, parts = playlists.len(), seconds, "replay ready");
        Ok(())
    }

    /// Cuts one file into HLS segments without re-encoding. Returns nothing when the file is not usable.
    async fn convert(&self, input: &Path, output: &Path, index: usize) -> Result<Vec<Segment>, RecorderError> {
        let playlist = output.join(format!("{index}.m3u8"));
        let result = Command::new(&self.ffmpeg)
            // A crash cuts the last packet of a file; discarding it saves the rest
            .args(["-nostdin", "-v", "error", "-y", "-fflags", "+discardcorrupt", "-f", "flv", "-i"])
            .arg(input)
            .args(["-map", "0:v:0?", "-map", "0:a:0?", "-c", "copy"])
            .args(["-f", "hls", "-hls_time", "6", "-hls_playlist_type", "vod", "-hls_segment_filename"])
            .arg(output.join(format!("{index}-%05d.ts")))
            .arg(&playlist)
            .kill_on_drop(true)
            .output()
            .await?;
        if !result.status.success() {
            tracing::warn!(file = %input.display(), message = %String::from_utf8_lossy(&result.stderr), "FFmpeg failed");
            return Ok(Vec::new());
        }
        let segments = read_segments(&fs::read_to_string(&playlist).await?);
        fs::remove_file(playlist).await?;
        Ok(segments)
    }

    /// Deletes recorded files of deleted rooms, and files that no replay used within the retention period.
    async fn clean_raw(&self) -> Result<(), RecorderError> {
        let rooms: Vec<Uuid> = file_names(&self.directory.join("raw")).await?.iter().filter_map(|n| n.parse().ok()).collect();
        if rooms.is_empty() {
            return Ok(());
        }
        let deleted = self.store.deleted_rooms(&rooms).await?;
        let retention = Duration::from_secs(u64::from(self.keep_days) * 86400);
        for room in rooms {
            let directory = self.directory.join("raw").join(room.to_string());
            if deleted.contains(&room) {
                remove_directory(&directory).await?;
                continue;
            }
            for name in file_names(&directory).await? {
                let path = directory.join(name);
                if age(&path).await? > retention {
                    fs::remove_file(path).await?;
                }
            }
        }
        Ok(())
    }
}

/// Lists the files of a room by start time.
async fn read_parts(directory: &Path) -> Result<Vec<Part>, RecorderError> {
    let mut parts = Vec::new();
    for name in file_names(directory).await? {
        let (stem, is_unfinished) = name.strip_suffix(".tmp").map_or((name.as_str(), false), |stem| (stem, true));
        let Some(started_ms) = stem.strip_suffix(".flv").and_then(|s| s.parse().ok()) else { continue };
        let path = directory.join(&name);
        let is_open = is_unfinished && age(&path).await? < ABANDONED_AFTER;
        parts.push(Part { path, started_ms, is_open });
    }
    parts.sort_by_key(|p| p.started_ms);
    Ok(parts)
}

fn read_segments(playlist: &str) -> Vec<Segment> {
    let lines: Vec<&str> = playlist.lines().collect();
    let segments = lines.windows(2).filter_map(|pair| {
        let seconds = pair[0].strip_prefix("#EXTINF:")?.split(',').next()?.parse().ok()?;
        Some(Segment { seconds, lines: [pair[0].into(), pair[1].into()] })
    });
    segments.collect()
}

/// Joins the parts to one playlist.
fn join(parts: &[Vec<Segment>]) -> String {
    let longest = parts.iter().flatten().map(|s| s.seconds).fold(1.0, f64::max).ceil();
    let mut text = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:{longest}\n#EXT-X-MEDIA-SEQUENCE:0\n"
    );
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            text.push_str("#EXT-X-DISCONTINUITY\n");
        }
        for line in part.iter().flat_map(|s| &s.lines) {
            text.push_str(line);
            text.push('\n');
        }
    }
    text.push_str("#EXT-X-ENDLIST\n");
    text
}

fn milliseconds(seconds: f64) -> i64 {
    i64::try_from(Duration::from_secs_f64(seconds).as_millis()).unwrap_or(i64::MAX)
}

/// Lists names in a directory; a missing one is empty.
async fn file_names(directory: &Path) -> io::Result<Vec<String>> {
    let mut entries = match fs::read_dir(directory).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.extend(entry.file_name().into_string());
    }
    Ok(names)
}

async fn directory_size(directory: &Path) -> io::Result<i64> {
    let mut size = 0;
    for name in file_names(directory).await? {
        size += fs::metadata(directory.join(name)).await?.len();
    }
    Ok(i64::try_from(size).unwrap_or(i64::MAX))
}

async fn remove_directory(directory: &Path) -> io::Result<()> {
    match fs::remove_dir_all(directory).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

async fn age(path: &Path) -> io::Result<Duration> {
    let modified = fs::metadata(path).await?.modified()?;
    Ok(SystemTime::now().duration_since(modified).unwrap_or_default())
}
