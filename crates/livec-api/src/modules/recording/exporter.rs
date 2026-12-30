//! Makes clips and MP4 files from replays, one after the other, without re-encoding.
//!
//! A clip is a directory `clips/<clip>` like a replay. An MP4 file is `downloads/<replay or clip>.mp4`, and is there when it is
//! complete. Unfinished work has `.tmp` appended.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use tokio::{fs, io, process::Command, sync::Notify, time::timeout};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    Media, Range, RecorderError, WaitingClip,
    conversion::{Conversion, Ffmpeg, Segment, Source, join, milliseconds, split, within},
    files::{file_names, free_bytes, remove_directory},
    mp4,
};
use crate::{error::ApiError, store::Store};

const INTERVAL: Duration = Duration::from_secs(10);
const MAX_WAITING: usize = 10;
/// How long a failure is told.
const KEEP_FAILURE: Duration = Duration::from_secs(6 * 3600);

const DISK_FULL: ApiError = ApiError::conflict("disk_full");

pub struct Exporting {
    /// The volume of the recordings.
    pub directory: PathBuf,
    pub ffmpeg: PathBuf,
    /// For the conversion of one part of a clip, or for one MP4 file.
    pub time_limit: Duration,
    /// Bytes that stay free.
    pub reserve: u64,
}

pub struct Exporter {
    settings: Exporting,
    /// MP4 files that are not there: those that wait, in their order, and those that failed.
    files: Mutex<Vec<(Media, Progress)>>,
    wake: Notify,
}

#[derive(Clone, Copy, PartialEq)]
enum Progress {
    Waiting,
    Failed(&'static str, Instant),
}

#[derive(Debug, PartialEq, Eq)]
pub enum FileState {
    None,
    Preparing,
    /// With the code of the reason.
    Failed(&'static str),
    /// With its size.
    Ready(u64),
}

impl Media {
    fn id(self) -> Uuid {
        match self {
            Self::Replay(id) | Self::Clip(id) => id,
        }
    }

    /// Its directory in the volume of the recordings.
    fn path(self) -> PathBuf {
        let kind = if matches!(self, Self::Replay(_)) { "ready" } else { "clips" };
        Path::new(kind).join(self.id().to_string())
    }
}

/// Segments of one part of a replay.
struct Piece {
    segments: Vec<Segment>,
    /// The wanted range in seconds, counted from the first segment.
    start: f64,
    end: f64,
}

impl Exporter {
    pub fn new(settings: Exporting) -> Self {
        Self { settings, files: Mutex::default(), wake: Notify::new() }
    }

    /// Works until `stop`, which cuts off FFmpeg.
    pub async fn run(&self, store: &Store, stop: &CancellationToken) {
        if let Err(error) = self.remove_unfinished().await {
            tracing::warn!(%error, "unfinished clips and MP4 files not removed");
        }
        while !stop.is_cancelled() {
            match self.round(store, stop).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "clip not made"),
            }
            stop.run_until_cancelled(timeout(INTERVAL, self.wake.notified())).await;
        }
    }

    /// Makes at most one clip and one MP4 file, so that neither kind holds up the other. Tells whether there was one.
    pub async fn round(&self, store: &Store, stop: &CancellationToken) -> Result<bool, sqlx::Error> {
        let clip = match store.waiting_clip().await {
            Ok(Some(clip)) => self.make_clip(store, &clip, stop).await.map(|()| true),
            Ok(None) => Ok(false),
            Err(error) => Err(error),
        };
        let file = self.files().iter().find(|(_, progress)| *progress == Progress::Waiting).map(|(media, _)| *media);
        if let Some(media) = file.filter(|_| !stop.is_cancelled()) {
            self.make_file(media, stop).await;
        }
        Ok(clip? || file.is_some())
    }

    /// Lets a new clip be made at once.
    pub(super) fn wake(&self) {
        self.wake.notify_one();
    }

    /// Refuses a clip that does not fit on the disk.
    pub(super) async fn check_space(&self, replay: Uuid, range: Range) -> Result<(), ApiError> {
        let media = Media::Replay(replay);
        let pieces = cut(self.parts(media).await?, range);
        let has_space = self.has_space(media, pieces.iter().flat_map(|piece| &piece.segments)).await?;
        if has_space { Ok(()) } else { Err(DISK_FULL) }
    }

    /// Lets an MP4 file be made, unless it waits or is there.
    pub async fn request_file(&self, media: Media) -> Result<FileState, ApiError> {
        let state = self.file_state(media).await?;
        if matches!(state, FileState::Preparing | FileState::Ready(_)) {
            return Ok(state);
        }
        if !self.has_space(media, self.parts(media).await?.iter().flatten()).await? {
            return Err(DISK_FULL);
        }
        let mut files = self.files();
        files.retain(|(_, progress)| !matches!(progress, Progress::Failed(_, since) if since.elapsed() > KEEP_FAILURE));
        // Another request may have come first
        if !files.contains(&(media, Progress::Waiting)) {
            if files.iter().filter(|(_, progress)| *progress == Progress::Waiting).count() >= MAX_WAITING {
                return Err(ApiError::conflict("files_waiting"));
            }
            files.retain(|(other, _)| *other != media);
            files.push((media, Progress::Waiting));
        }
        drop(files);
        self.wake();
        Ok(FileState::Preparing)
    }

    pub async fn file_state(&self, media: Media) -> io::Result<FileState> {
        let progress = self.files().iter().find(|(other, _)| *other == media).map(|(_, progress)| *progress);
        // A finished file is there before it leaves the list
        match progress {
            Some(Progress::Waiting) => Ok(FileState::Preparing),
            Some(Progress::Failed(code, _)) => Ok(FileState::Failed(code)),
            None => match fs::metadata(self.download(media.id())).await {
                Ok(file) => Ok(FileState::Ready(file.len())),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(FileState::None),
                Err(error) => Err(error),
            },
        }
    }

    fn files(&self) -> MutexGuard<'_, Vec<(Media, Progress)>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn download(&self, id: Uuid) -> PathBuf {
        self.settings.directory.join(format!("downloads/{id}.mp4"))
    }

    fn ffmpeg(&self) -> Ffmpeg<'_> {
        Ffmpeg { program: &self.settings.ffmpeg, time_limit: self.settings.time_limit }
    }

    /// Removes what a killed service left.
    async fn remove_unfinished(&self) -> io::Result<()> {
        for kind in ["clips", "downloads"] {
            let directory = self.settings.directory.join(kind);
            for name in file_names(&directory).await?.iter().filter(|name| name.ends_with(".tmp")) {
                remove_directory(&directory.join(name)).await?;
            }
        }
        Ok(())
    }

    async fn parts(&self, media: Media) -> io::Result<Vec<Vec<Segment>>> {
        let playlist = self.settings.directory.join(media.path()).join("index.m3u8");
        Ok(split(&fs::read_to_string(playlist).await?))
    }

    async fn size(&self, media: Media, segments: impl Iterator<Item = &Segment>) -> io::Result<u64> {
        let directory = self.settings.directory.join(media.path());
        let mut size = 0;
        for segment in segments {
            size += fs::metadata(directory.join(&segment.lines[1])).await?.len();
        }
        Ok(size)
    }

    /// Tells whether a copy of the segments leaves the reserve free.
    async fn has_space(&self, media: Media, segments: impl Iterator<Item = &Segment>) -> io::Result<bool> {
        let needed = self.size(media, segments).await?.saturating_add(self.settings.reserve);
        Ok(free_bytes(&self.settings.directory).await? >= needed)
    }

    async fn make_clip(&self, store: &Store, clip: &WaitingClip, stop: &CancellationToken) -> Result<(), sqlx::Error> {
        let target = self.settings.directory.join(Media::Clip(clip.id).path());
        let work = target.with_extension("tmp");
        let made = async {
            let Some(seconds) = self.cut_clip(clip, &work, stop).await? else { return Ok(None) };
            // An earlier attempt may have ended before its result was stored
            remove_directory(&target).await?;
            fs::rename(&work, &target).await?;
            Ok::<_, RecorderError>(Some(milliseconds(seconds)))
        };
        let result = made.await;
        remove_work(&work).await;
        match result {
            Ok(None) => Ok(()),
            Ok(duration) => {
                tracing::info!(clip = %clip.id, duration, "clip ready");
                store.finish_clip(clip, duration).await
            }
            Err(error) => {
                tracing::warn!(%error, clip = %clip.id, "clip not made");
                store.finish_clip(clip, None).await
            }
        }
    }

    /// Writes the files of a clip and gives its length in seconds, or nothing after a stop.
    async fn cut_clip(&self, clip: &WaitingClip, work: &Path, stop: &CancellationToken) -> Result<Option<f64>, RecorderError> {
        let replay = Media::Replay(clip.broadcast_id);
        let pieces = cut(self.parts(replay).await?, Range { start_ms: clip.start_ms, end_ms: clip.end_ms });
        if !self.has_space(replay, pieces.iter().flat_map(|piece| &piece.segments)).await? {
            return Err(RecorderError::DiskFull);
        }
        remove_directory(work).await?;
        fs::create_dir_all(work).await?;
        let source = work.join("source.m3u8");
        let mut parts = Vec::new();
        for (index, piece) in pieces.into_iter().enumerate() {
            fs::write(&source, playlist(replay, piece.segments)).await?;
            let made = match self.ffmpeg().convert(Source::Segments(&source), work, index, stop).await? {
                Conversion::CutOff => return Ok(None),
                Conversion::Done(segments) if !segments.is_empty() => segments,
                Conversion::Done(_) | Conversion::Failed => return Err(RecorderError::FailedPart),
            };
            let names: Vec<String> = made.iter().map(|segment| segment.lines[1].clone()).collect();
            let (_, kept) = within(made, piece.start, piece.end);
            for name in names.iter().filter(|name| !kept.iter().any(|segment| segment.lines[1] == **name)) {
                fs::remove_file(work.join(name)).await?;
            }
            // Rounding can leave nothing of a part whose edge the range only touches
            if !kept.is_empty() {
                parts.push(kept);
            }
        }
        if parts.is_empty() {
            return Err(RecorderError::FailedPart);
        }
        fs::remove_file(source).await?;
        fs::write(work.join("index.m3u8"), join(&parts)).await?;
        Ok(Some(parts.iter().flatten().map(|segment| segment.seconds).sum()))
    }

    async fn make_file(&self, media: Media, stop: &CancellationToken) {
        let target = self.download(media.id());
        let work = target.with_extension("tmp");
        let made = async {
            let Some(path) = self.copy_to_mp4(media, &work, stop).await? else { return Ok(false) };
            fs::rename(path, &target).await?;
            Ok::<_, RecorderError>(true)
        };
        let result = made.await;
        remove_work(&work).await;
        let failure = match result {
            // Repeated only on request, because nothing remembers it over a restart
            Ok(false) => return,
            Ok(true) => {
                tracing::info!(id = %media.id(), "MP4 file ready");
                None
            }
            Err(error) => {
                tracing::warn!(%error, id = %media.id(), "MP4 file not made");
                Some(match error {
                    RecorderError::DiskFull => "disk_full",
                    RecorderError::MixedSound => "mixed_sound",
                    _ => "conversion_failed",
                })
            }
        };
        let mut files = self.files();
        files.retain(|(other, _)| *other != media);
        files.extend(failure.map(|code| (media, Progress::Failed(code, Instant::now()))));
    }

    /// Copies all parts into one MP4 file and gives its path, or nothing after a stop.
    async fn copy_to_mp4(&self, media: Media, work: &Path, stop: &CancellationToken) -> Result<Option<PathBuf>, RecorderError> {
        let parts = self.parts(media).await?;
        let size = self.size(media, parts.iter().flatten()).await?;
        if !self.has_space(media, parts.iter().flatten()).await? {
            return Err(RecorderError::DiskFull);
        }
        remove_directory(work).await?;
        fs::create_dir_all(work).await?;
        let directory = self.settings.directory.join(media.path());
        let mut inputs = Vec::new();
        for (index, segments) in parts.into_iter().enumerate() {
            if segments.is_empty() {
                return Err(RecorderError::FailedPart);
            }
            let tracks = mp4::read_tracks(segments.iter().map(|segment| directory.join(&segment.lines[1]))).await?;
            let seconds = segments.iter().map(|segment| segment.seconds).sum();
            inputs.push(mp4::Part { seconds, tracks });
            fs::write(work.join(format!("{index}.m3u8")), playlist(media, segments)).await?;
        }
        if mp4::has_mixed_sound(&inputs) {
            return Err(RecorderError::MixedSound);
        }
        let path = work.join("file.mp4");
        let mut command = Command::new(&self.settings.ffmpeg);
        mp4::write_arguments(&mut command, &inputs, work, &path).await?;
        match self.ffmpeg().run(&mut command, stop).await {
            None => return Ok(None),
            Some(Ok(())) => {}
            Some(Err(message)) => {
                tracing::warn!(id = %media.id(), message, "FFmpeg failed");
                return Err(RecorderError::FailedPart);
            }
        }
        let seconds: f64 = inputs.iter().map(|part| part.seconds).sum();
        // The packets of quiet pictures are mostly padding, which an MP4 file does not have
        let is_complete = fs::metadata(&path).await?.len() >= size / 10
            && mp4::read_seconds(&path).await?.is_some_and(|length| length >= seconds - 1.0);
        if is_complete { Ok(Some(path)) } else { Err(RecorderError::FailedPart) }
    }
}

/// Takes what touches the range from each part of a replay. All times count from its start.
fn cut(parts: Vec<Vec<Segment>>, range: Range) -> Vec<Piece> {
    let seconds = |ms: i64| Duration::from_millis(ms.try_into().unwrap_or_default()).as_secs_f64();
    let (start, end) = (seconds(range.start_ms), seconds(range.end_ms));
    let (mut at, mut pieces) = (0.0, Vec::new());
    for part in parts {
        let length: f64 = part.iter().map(|segment| segment.seconds).sum();
        let (first, segments) = within(part, start - at, end - at);
        if !segments.is_empty() {
            pieces.push(Piece { segments, start: start - at - first, end: end - at - first });
        }
        at += length;
    }
    pieces
}

/// A playlist of segments that FFmpeg reads from a directory next to that of the media.
fn playlist(media: Media, mut segments: Vec<Segment>) -> String {
    for segment in &mut segments {
        segment.lines[1] = format!("../../{}/{}", media.path().display(), segment.lines[1]);
    }
    join(&[segments])
}

/// Whatever ended the work, its files must not take space.
async fn remove_work(work: &Path) {
    if let Err(error) = remove_directory(work).await {
        tracing::warn!(%error, directory = %work.display(), "unfinished files not removed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(index: usize, seconds: &[f64]) -> Vec<Segment> {
        let segment =
            |(number, seconds): (usize, &f64)| Segment { seconds: *seconds, lines: [String::new(), format!("{index}-{number}")] };
        seconds.iter().enumerate().map(segment).collect()
    }

    #[test]
    fn a_range_takes_the_segments_that_it_touches() {
        let pieces = |start_ms, end_ms| {
            let parts = vec![part(0, &[6.0, 6.0, 3.0]), part(1, &[6.0, 2.0]), part(2, &[4.0])];
            let pieces = cut(parts, Range { start_ms, end_ms }).into_iter().map(|piece| {
                let names: Vec<String> = piece.segments.into_iter().map(|segment| segment.lines[1].clone()).collect();
                (names.join(" "), piece.start, piece.end)
            });
            pieces.collect::<Vec<_>>()
        };
        assert_eq!(pieces(7000, 11_000), [("0-1".into(), 1.0, 5.0)]);
        assert_eq!(pieces(6000, 12_000), [("0-1".into(), 0.0, 6.0)], "edges belong to what follows");
        assert_eq!(
            pieces(13_000, 24_000),
            [("0-2".into(), 1.0, 12.0), ("1-0 1-1".into(), -2.0, 9.0), ("2-0".into(), -10.0, 1.0)]
        );
        assert_eq!(pieces(0, 27_000).len(), 3);
    }
}
