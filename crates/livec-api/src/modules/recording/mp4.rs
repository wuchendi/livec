//! One MP4 file from the parts of a replay or clip.
//!
//! FFmpeg takes the tracks from the first file of a list, so pictures and sound have a list each, with only the parts that have
//! them. What lies between is a gap in that track.

use std::{fmt::Write, path::Path};

use tokio::{
    fs::{self, File},
    io::{self, AsyncReadExt, AsyncSeekExt},
    process::Command,
};

/// Between two parts, because the playlist leaves out the length of the last frame and sound can last a little longer.
const PAUSE: f64 = 0.1;

pub(super) struct Part {
    pub seconds: f64,
    pub tracks: Tracks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tracks {
    pub video: bool,
    pub audio: bool,
}

/// Writes the lists of the parts, which are `<index>.m3u8` in the directory, and tells FFmpeg to copy them.
pub(super) async fn write_arguments(command: &mut Command, parts: &[Part], work: &Path, output: &Path) -> io::Result<()> {
    command.args(["-nostdin", "-v", "error", "-y"]);
    let mut maps = Vec::new();
    for (kind, has_track) in [("v", (|tracks| tracks.video) as fn(Tracks) -> bool), ("a", |tracks| tracks.audio)] {
        let Some((offset, list)) = list(parts, has_track) else { continue };
        let path = work.join(format!("{kind}.txt"));
        fs::write(&path, list).await?;
        command.args(["-itsoffset", &format!("{offset:.6}"), "-f", "concat", "-i"]).arg(path);
        maps.push(format!("{}:{kind}:0?", maps.len()));
    }
    for map in maps {
        command.args(["-map", &map]);
    }
    // The filter finds the headers of each part, so that each resolution gets a description of its own in the index. With
    // faststart the index comes first, and players start before the end of the download
    command.args(["-c", "copy", "-bsf:v", "extract_extradata", "-movflags", "+faststart"]).arg(output);
    Ok(())
}

/// Lists the parts with a track, each as long as until the next one, and gives when the first one starts.
fn list(parts: &[Part], has_track: impl Fn(Tracks) -> bool) -> Option<(f64, String)> {
    let mut offset = 0.0;
    let mut entries: Vec<(usize, f64)> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let seconds = part.seconds + PAUSE;
        if has_track(part.tracks) {
            entries.push((index, seconds));
        } else if let Some((_, length)) = entries.last_mut() {
            *length += seconds;
        } else {
            offset += seconds;
        }
    }
    let mut text = String::from("ffconcat version 1.0\n");
    for (index, seconds) in &entries {
        writeln!(text, "file {index}.m3u8\nduration {seconds:.6}").ok()?;
    }
    (!entries.is_empty()).then_some((offset, text))
}

/// Reads what an MPEG-TS segment contains.
pub(super) async fn read_tracks(segment: &Path) -> io::Result<Tracks> {
    let mut start = Vec::new();
    File::open(segment).await?.take(188 * 16).read_to_end(&mut start).await?;
    // Without a table, FFmpeg looks for both
    Ok(start.as_chunks::<188>().0.iter().find_map(|packet| tracks(packet)).unwrap_or(Tracks { video: true, audio: true }))
}

/// Reads the program map table that FFmpeg writes at the start of each segment.
fn tracks(packet: &[u8]) -> Option<Tracks> {
    let [0x47, 0x50, 0x00, _, 0x00, table @ ..] = packet else { return None };
    let [0x02, length @ .., _, _, _, _, _, _, _] = table.get(..10)? else { return None };
    let number = |high: u8, low: u8| usize::from(high & 0x0f) << 8 | usize::from(low);
    let end = 3 + number(length[0], length[1]) - 4;
    let mut streams = table.get(12 + number(*table.get(10)?, *table.get(11)?)..end)?;
    let mut tracks = Tracks { video: false, audio: false };
    while let [kind, _, _, high, low, rest @ ..] = streams {
        // MPEG audio and AAC
        if matches!(kind, 0x03 | 0x04 | 0x0f | 0x11) {
            tracks.audio = true;
        } else {
            tracks.video = true;
        }
        streams = rest.get(number(*high, *low)..)?;
    }
    Some(tracks)
}

/// Gives the length that the index tells, or nothing when the file has no index at its start or is cut off.
pub(super) async fn read_seconds(path: &Path) -> io::Result<Option<f64>> {
    let mut file = File::open(path).await?;
    let length = file.metadata().await?.len();
    let (mut at, mut seconds, mut has_media) = (0, None, false);
    while at < length {
        file.seek(io::SeekFrom::Start(at)).await?;
        let mut start = Vec::new();
        (&mut file).take(48).read_to_end(&mut start).await?;
        let Some((size, kind)) = read_box(&start) else { return Ok(None) };
        match kind {
            b"moov" if !has_media => seconds = read_header(&start),
            b"mdat" => has_media = true,
            _ => {}
        }
        match at.checked_add(size) {
            Some(end) if end <= length => at = end,
            _ => return Ok(None),
        }
    }
    Ok(seconds.filter(|_| has_media))
}

/// Gives the size and the kind of a box.
fn read_box(start: &[u8]) -> Option<(u64, &[u8; 4])> {
    let kind = start.get(4..8)?.try_into().ok()?;
    match u64::from(read_number(start, 0)?) {
        1 => Some((u64::from(read_number(start, 8)?) << 32 | u64::from(read_number(start, 12)?), kind)),
        size => (size >= 8).then_some((size, kind)),
    }
}

/// Reads the length from the first box of the index, `mvhd`.
fn read_header(index: &[u8]) -> Option<f64> {
    let is_long = *index.get(16)? == 1;
    let (scale, length) = if is_long {
        let high = f64::from(read_number(index, 40)?) * 2_f64.powi(32);
        (read_number(index, 36)?, high + f64::from(read_number(index, 44)?))
    } else {
        (read_number(index, 28)?, f64::from(read_number(index, 32)?))
    };
    (index.get(12..16)? == b"mvhd" && scale > 0).then(|| length / f64::from(scale))
}

fn read_number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: Tracks = Tracks { video: true, audio: true };

    #[test]
    fn a_part_without_a_track_is_a_gap_in_it() {
        let silent = Tracks { video: true, audio: false };
        let parts = [(8.0, silent), (20.0, BOTH), (4.0, silent), (6.0, BOTH)].map(|(seconds, tracks)| Part { seconds, tracks });
        let (offset, audio) = list(&parts, |tracks| tracks.audio).unwrap();
        assert!((offset - 8.1).abs() < 0.001);
        assert_eq!(audio, "ffconcat version 1.0\nfile 1.m3u8\nduration 24.200000\nfile 3.m3u8\nduration 6.100000\n");
        let (offset, video) = list(&parts, |tracks| tracks.video).unwrap();
        assert!(offset == 0.0 && video.matches("file").count() == 4);
        assert!(list(&parts[..1], |tracks| tracks.audio).is_none());
    }

    #[test]
    fn the_table_of_a_segment_tells_its_tracks() {
        let packet = |streams: &[u8]| {
            let length = u8::try_from(9 + streams.len() + 4).unwrap();
            let mut packet = vec![0x47, 0x50, 0, 0x10, 0, 2, 0xb0, length, 0, 1, 0xc1, 0, 0, 0xe1, 0, 0xf0, 0];
            packet.extend_from_slice(streams);
            packet.resize(188, 0xff);
            packet
        };
        let (video, audio) = ([0x1b, 0xe1, 0, 0xf0, 0], [0x0f, 0xe1, 1, 0xf0, 2, 9, 9]);
        assert_eq!(tracks(&packet(&[&video[..], &audio].concat())), Some(BOTH));
        assert_eq!(tracks(&packet(&video)), Some(Tracks { video: true, audio: false }));
        assert_eq!(tracks(&packet(&audio)), Some(Tracks { video: false, audio: true }));
        assert_eq!(tracks(&[0x47; 188]), None);
    }
}
