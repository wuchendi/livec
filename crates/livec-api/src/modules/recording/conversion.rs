//! Copies recordings from one format to another with FFmpeg, without re-encoding, and checks the results.

use std::{path::Path, time::Duration};

use tokio::{fs, io, process::Command, time::timeout};
use tokio_util::sync::CancellationToken;

use super::{RecorderError, files::file_names};

/// The size of an MPEG-TS packet.
const PACKET: u64 = 188;

pub(super) enum Conversion {
    /// Without segments, the file has nothing playable.
    Done(Vec<Segment>),
    Failed,
    /// Because of `stop`, or because the file is gone.
    CutOff,
}

#[derive(Clone)]
pub(super) struct Segment {
    pub seconds: f64,
    /// The `EXTINF` line and the file name.
    pub lines: [String; 2],
}

/// What is cut into segments. They start with a keyframe and have the given length or, if longer, that of the keyframe
/// interval.
#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    /// A file of the media server, for segments of 6 s.
    Recorded(&'a Path),
    /// A playlist with segments of a replay, for segments of 1 s, so that each has usually one keyframe.
    Segments(&'a Path),
}

pub(super) struct Ffmpeg<'a> {
    pub program: &'a Path,
    /// For one file.
    pub time_limit: Duration,
}

impl Ffmpeg<'_> {
    /// Gives what went wrong, or nothing after a stop, which ends the process.
    pub async fn run(&self, command: &mut Command, stop: &CancellationToken) -> Option<Result<(), String>> {
        let output = command.kill_on_drop(true).output();
        Some(match stop.run_until_cancelled(timeout(self.time_limit, output)).await? {
            Err(_) => Err("time limit reached".into()),
            Ok(Err(error)) => Err(error.to_string()),
            Ok(Ok(result)) if result.status.success() => Ok(()),
            Ok(Ok(result)) => Err(String::from_utf8_lossy(&result.stderr).into_owned()),
        })
    }

    /// Cuts a source into HLS segments without re-encoding.
    pub async fn convert(
        &self,
        source: Source<'_>,
        output: &Path,
        index: usize,
        stop: &CancellationToken,
    ) -> Result<Conversion, RecorderError> {
        let playlist = output.join(format!("{index}.m3u8"));
        let (format, input, seconds) = match source {
            Source::Recorded(path) => ("flv", path, "6"),
            Source::Segments(path) => ("hls", path, "1"),
        };
        let mut command = Command::new(self.program);
        command
            // A crash cuts the last packet of a file; discarding it saves the rest
            .args(["-nostdin", "-v", "error", "-y", "-fflags", "+discardcorrupt", "-f", format, "-i"])
            .arg(input)
            .args(["-map", "0:v:0?", "-map", "0:a:0?", "-c", "copy"])
            .args(["-f", "hls", "-hls_time", seconds, "-hls_playlist_type", "vod", "-hls_segment_filename"])
            .arg(output.join(format!("{index}-%05d.ts")))
            .arg(&playlist);
        let result = match self.run(&mut command, stop).await {
            None => return Ok(Conversion::CutOff),
            Some(Ok(())) => read_output(&playlist).await?,
            Some(Err(message)) => Err(message),
        };
        match result {
            Ok(segments) => Ok(Conversion::Done(segments)),
            Err(_) if !fs::try_exists(input).await? => Ok(Conversion::CutOff),
            Err(message) => {
                tracing::warn!(file = %input.display(), message, "FFmpeg failed");
                Ok(Conversion::Failed)
            }
        }
    }
}

/// Takes the segments of one part from its playlist, or tells what is cut off: FFmpeg reports no error when the disk is full.
async fn read_output(playlist: &Path) -> io::Result<Result<Vec<Segment>, String>> {
    let text = match fs::read_to_string(playlist).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Ok(Vec::new())),
        text => text?,
    };
    if !text.trim_end().ends_with("#EXT-X-ENDLIST") {
        return Ok(Err("the playlist is cut off".into()));
    }
    let mut segments = Vec::new();
    for segment in read_segments(&text) {
        let name = &segment.lines[1];
        let size = match fs::metadata(playlist.with_file_name(name)).await {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            file => Some(file?.len()),
        };
        match size {
            // The input has codec headers but no frames. On a full disk the playlist would be cut off too
            Some(0) if segment.seconds == 0.0 => {}
            Some(size) if size > 0 && size.is_multiple_of(PACKET) => segments.push(segment),
            _ => return Ok(Err(format!("segment {name} is cut off"))),
        }
    }
    fs::remove_file(playlist).await?;
    Ok(Ok(segments))
}

fn read_segments(playlist: &str) -> Vec<Segment> {
    let lines: Vec<&str> = playlist.lines().collect();
    let segments = lines.windows(2).filter_map(|pair| {
        let seconds = pair[0].strip_prefix("#EXTINF:")?.split(',').next()?.parse().ok()?;
        Some(Segment { seconds, lines: [pair[0].into(), pair[1].into()] })
    });
    segments.collect()
}

/// Gives the segments that touch the time from `start` to `end`, which counts from the first one, and when they begin.
pub(super) fn within(segments: Vec<Segment>, start: f64, end: f64) -> (f64, Vec<Segment>) {
    let (mut at, mut first, mut kept) = (0.0, None, Vec::new());
    for segment in segments {
        let next = at + segment.seconds;
        if next > start && at < end {
            first.get_or_insert(at);
            kept.push(segment);
        }
        at = next;
    }
    (first.unwrap_or_default(), kept)
}

/// Reads the parts of a playlist that `join` made.
pub(super) fn split(playlist: &str) -> Vec<Vec<Segment>> {
    playlist.split("#EXT-X-DISCONTINUITY\n").map(read_segments).collect()
}

/// Joins the parts to one playlist.
pub(super) fn join(parts: &[Vec<Segment>]) -> String {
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

pub(super) fn milliseconds(seconds: f64) -> i64 {
    i64::try_from(Duration::from_secs_f64(seconds).as_millis()).unwrap_or(i64::MAX)
}

/// Removes what FFmpeg wrote for the part with the given index.
pub(super) async fn remove_output(work: &Path, index: usize) -> io::Result<()> {
    for name in file_names(work).await? {
        if name.split(['-', '.']).next() == Some(index.to_string().as_str()) {
            fs::remove_file(work.join(name)).await?;
        }
    }
    Ok(())
}
