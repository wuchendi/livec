//! One MP4 file from the parts of a replay or clip.
//!
//! FFmpeg takes the tracks from the first file of a list, so pictures and sound have a list each, with only the parts that have
//! them. What lies between is a gap in that track.

use std::{
    fmt::Write,
    path::{Path, PathBuf},
};

use tokio::{
    fs::{self, File},
    io::{self, AsyncReadExt, AsyncSeekExt, BufReader},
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
    /// Missing when no frame was found.
    pub sound: Option<Sound>,
}

/// The codec, sample rate and channels, as the headers of the frames hold them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sound {
    kind: u8,
    fields: [u8; 3],
}

/// The codec and the packet identifier from the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AudioStream {
    kind: u8,
    id: [u8; 2],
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

/// Tells whether the parts have different sound, of which one stream copy would describe only the first.
pub(super) fn has_mixed_sound(parts: &[Part]) -> bool {
    let mut sounds = parts.iter().filter_map(|part| part.tracks.sound);
    let first = sounds.next();
    sounds.any(|sound| Some(sound) != first)
}

/// Reads what the MPEG-TS segments of a part contain, up to the first sound.
pub(super) async fn read_tracks(segments: impl Iterator<Item = PathBuf>) -> io::Result<Tracks> {
    let mut table = None;
    for segment in segments {
        let mut file = BufReader::new(File::open(segment).await?);
        let mut packet = [0; 188];
        while read_packet(&mut file, &mut packet).await? {
            let Some((tracks, audio)) = &mut table else {
                table = read_table(&packet);
                continue;
            };
            let Some(audio) = audio else { return Ok(*tracks) };
            tracks.sound = read_sound(&packet, *audio);
            if tracks.sound.is_some() {
                return Ok(*tracks);
            }
        }
    }
    // Without a table, FFmpeg looks for both
    Ok(table.map_or(Tracks { video: true, audio: true, sound: None }, |(tracks, _)| tracks))
}

/// Tells whether there was one more packet.
async fn read_packet(file: &mut BufReader<File>, packet: &mut [u8; 188]) -> io::Result<bool> {
    match file.read_exact(packet).await {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        result => result.map(|_| true),
    }
}

/// Reads the program map table that FFmpeg writes at the start of each segment.
fn read_table(packet: &[u8]) -> Option<(Tracks, Option<AudioStream>)> {
    let [0x47, 0x50, 0x00, _, 0x00, table @ ..] = packet else { return None };
    let [0x02, length @ .., _, _, _, _, _, _, _] = table.get(..10)? else { return None };
    let number = |high: u8, low: u8| usize::from(high & 0x0f) << 8 | usize::from(low);
    let end = 3 + number(length[0], length[1]) - 4;
    let mut streams = table.get(12 + number(*table.get(10)?, *table.get(11)?)..end)?;
    let (mut video, mut audio) = (false, None);
    while let [kind, id_high, id_low, high, low, rest @ ..] = streams {
        // MPEG audio and AAC
        if matches!(kind, 0x03 | 0x04 | 0x0f | 0x11) {
            audio = Some(AudioStream { kind: *kind, id: [id_high & 0x1f, *id_low] });
        } else {
            video = true;
        }
        streams = rest.get(number(*high, *low)..)?;
    }
    Some((Tracks { video, audio: audio.is_some(), sound: None }, audio))
}

/// Reads the header of the first frame, when the packet begins a group of frames of the stream.
fn read_sound(packet: &[u8; 188], stream: AudioStream) -> Option<Sound> {
    let [0x47, flags, id, control, rest @ ..] = packet else { return None };
    if [flags & 0x1f, *id] != stream.id || flags & 0x40 == 0 {
        return None;
    }
    // Further fields may come before the content
    let skipped = if control & 0x20 == 0 { 0 } else { 1 + usize::from(rest[0]) };
    let content = rest.get(skipped..)?;
    let [0, 0, 1, _, _, _, _, _, length, ..] = content else { return None };
    let [0xff, one, two, three, ..] = content.get(9 + usize::from(*length)..)? else { return None };
    let fields = match stream.kind {
        // AAC: profile and sample rate, and the number of channels
        0x0f if one & 0xf6 == 0xf0 => [0, two & 0xfd, three & 0xc0],
        // MPEG audio: version and layer, sample rate, and whether it is mono
        0x03 | 0x04 if one & 0xe0 == 0xe0 => [one & 0x1e, two & 0x0c, u8::from(three >> 6 == 3)],
        _ => return None,
    };
    Some(Sound { kind: stream.kind, fields })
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

    const BOTH: Tracks = Tracks { video: true, audio: true, sound: None };
    const SILENT: Tracks = Tracks { video: true, audio: false, sound: None };

    // The first bytes of frames that FFmpeg wrote
    const AAC_48_STEREO: [u8; 4] = [0xff, 0xf1, 0x4c, 0x80];
    const AAC_48_MONO: [u8; 4] = [0xff, 0xf1, 0x4c, 0x40];
    const AAC_44_STEREO: [u8; 4] = [0xff, 0xf1, 0x50, 0x80];
    const MP3_44_STEREO: [u8; 4] = [0xff, 0xfb, 0x90, 0x64];
    const MP3_44_MONO: [u8; 4] = [0xff, 0xfb, 0x50, 0xc4];

    const VIDEO: [u8; 5] = [0x1b, 0xe1, 0, 0xf0, 0];
    const AAC: [u8; 5] = [0x0f, 0xe1, 1, 0xf0, 0];
    const MP3: [u8; 5] = [0x03, 0xe1, 1, 0xf0, 0];

    fn packet(start: &[u8]) -> [u8; 188] {
        let mut packet = [0xff; 188];
        packet[..start.len()].copy_from_slice(start);
        packet
    }

    fn table(streams: &[u8]) -> [u8; 188] {
        let length = u8::try_from(9 + streams.len() + 4).unwrap();
        let start = [0x47, 0x50, 0, 0x10, 0, 2, 0xb0, length, 0, 1, 0xc1, 0, 0, 0xe1, 0, 0xf0, 0];
        packet(&[&start[..], streams].concat())
    }

    /// The start of a real packet, with the header of a frame.
    fn frame(header: [u8; 4]) -> [u8; 188] {
        let start = [0x47, 0x41, 1, 0x30, 1, 0x40, 0, 0, 1, 0xc0, 0x0b, 0x5c, 0x80, 0x80, 5, 0x21, 0, 7, 0xd8, 0x61];
        packet(&[&start[..], &header].concat())
    }

    /// Reads segments with the given packets.
    async fn read(segments: &[&[[u8; 188]]]) -> Tracks {
        let directory = tempfile::TempDir::new().unwrap();
        let path = |index: usize| directory.path().join(index.to_string());
        for (index, packets) in segments.iter().enumerate() {
            fs::write(path(index), packets.concat()).await.unwrap();
        }
        read_tracks((0..segments.len()).map(path)).await.unwrap()
    }

    #[test]
    fn a_part_without_a_track_is_a_gap_in_it() {
        let parts = [(8.0, SILENT), (20.0, BOTH), (4.0, SILENT), (6.0, BOTH)].map(|(seconds, tracks)| Part { seconds, tracks });
        let (offset, audio) = list(&parts, |tracks| tracks.audio).unwrap();
        assert!((offset - 8.1).abs() < 0.001);
        assert_eq!(audio, "ffconcat version 1.0\nfile 1.m3u8\nduration 24.200000\nfile 3.m3u8\nduration 6.100000\n");
        let (offset, video) = list(&parts, |tracks| tracks.video).unwrap();
        assert!(offset == 0.0 && video.matches("file").count() == 4);
        assert!(list(&parts[..1], |tracks| tracks.audio).is_none());
    }

    #[tokio::test]
    async fn the_table_of_a_segment_tells_its_tracks() {
        let audio = [0x0f, 0xe1, 1, 0xf0, 2, 9, 9];
        assert_eq!(read(&[&[table(&[&VIDEO[..], &audio].concat())]]).await, BOTH);
        assert_eq!(read(&[&[table(&VIDEO)]]).await, SILENT);
        assert_eq!(read(&[&[table(&audio)]]).await, Tracks { video: false, ..BOTH });
        assert_eq!(read(&[&[[0x47; 188]]]).await, BOTH, "no table");
    }

    #[tokio::test]
    async fn the_first_frame_tells_the_sound() {
        let mut sounds = Vec::new();
        for (stream, header) in
            [(AAC, AAC_48_STEREO), (AAC, AAC_48_MONO), (AAC, AAC_44_STEREO), (MP3, MP3_44_STEREO), (MP3, MP3_44_MONO)]
        {
            let table = table(&[VIDEO, stream].concat());
            let sound = read(&[&[table, frame(header)]]).await.sound.unwrap();
            assert!(!sounds.contains(&sound), "{header:x?}");
            sounds.push(sound);
            // Pictures come first, and can fill a segment
            let mut picture = frame(AAC_44_STEREO);
            picture[2] = 0;
            let late = read(&[&[[table].as_slice(), &[picture; 400]].concat(), &[table, picture, frame(header)]]).await;
            assert_eq!(late, Tracks { sound: Some(sound), ..BOTH });
        }
        // The rest of the header changes from frame to frame, as do bit rate and joint stereo
        let aac = table(&AAC);
        assert_eq!(read(&[&[aac, frame([0xff, 0xf0, 0x4e, 0xbf])]]).await.sound, Some(sounds[0]));
        assert_eq!(read(&[&[table(&MP3), frame([0xff, 0xfa, 0xb2, 0x04])]]).await.sound, Some(sounds[3]));
        assert_eq!(read(&[&[aac, frame([0; 4])]]).await.sound, None, "no header");
    }

    #[test]
    fn only_parts_with_sound_are_compared() {
        let aac = |header| read_sound(&frame(header), AudioStream { kind: 0x0f, id: [1, 1] });
        let is_mixed = |sounds: &[Option<Sound>]| {
            let part = |sound: &Option<Sound>| Part { seconds: 1.0, tracks: Tracks { sound: *sound, ..BOTH } };
            has_mixed_sound(&sounds.iter().map(part).collect::<Vec<_>>())
        };
        let (one, other) = (aac(AAC_48_STEREO), aac(AAC_44_STEREO));
        assert!(!is_mixed(&[]) && !is_mixed(&[None, None]) && !is_mixed(&[None, one, None, one]));
        assert!(is_mixed(&[None, one, None, other]) && is_mixed(&[one, one, aac(AAC_48_MONO)]));
    }
}
