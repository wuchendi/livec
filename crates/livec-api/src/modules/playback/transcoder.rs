//! Produces lower qualities with FFmpeg while somebody watches them.
//!
//! Each one is a child process, which reads the original from the media server and publishes the result there.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use tokio::{
    io::{self, AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::{Notify, watch},
    time::{sleep, timeout},
};
use tokio_util::sync::{CancellationToken, DropGuard};
use uuid::Uuid;

use crate::{
    error::ApiError,
    kit::{
        credential::{hash, random_secret},
        stream::{QUALITIES, Stream},
    },
    modules::{broadcast::Status, room::Room},
    servers::srs::Delivery,
    store::Store,
};

const INTERVAL: Duration = Duration::from_secs(1);
const INTERVAL_WHILE_STARTING: Duration = Duration::from_millis(250);
/// Lines of FFmpeg that go to the log when it fails.
const ERROR_LINES: usize = 5;

const UNAVAILABLE: ApiError = ApiError::conflict("quality_unavailable");
const BUSY: ApiError = ApiError::conflict("quality_busy");

pub struct Transcoding {
    pub ffmpeg: PathBuf,
    /// The media server, such as `rtmp://srs`.
    pub rtmp_url: String,
    /// Broadcasts with lower qualities at the same time, however many each has.
    pub limit: usize,
    /// How long one goes on without viewers.
    pub keep: Duration,
    /// Until the media server has its picture.
    pub start_within: Duration,
}

pub struct Transcoder {
    settings: Transcoding,
    running: Mutex<HashMap<Stream, Transcode>>,
    started: Notify,
}

struct Transcode {
    /// Lets this process read the original and publish the result.
    key_hash: Vec<u8>,
    /// The connection that published the original at the start.
    publisher: String,
    started: Instant,
    /// When somebody last asked for it or watched it.
    watched: Instant,
    has_picture: watch::Sender<bool>,
    /// Kills FFmpeg when this is dropped.
    _process: DropGuard,
}

/// The connection that publishes a live broadcast, and the qualities below its picture.
fn source(store: &Store, room: &Room) -> Option<(String, Vec<u32>)> {
    let original = store.live_stream(room.id).filter(|_| room.status == Some(Status::Live))?;
    let short_side = original.short_side?;
    Some((original.client_id, QUALITIES.into_iter().filter(|quality| *quality < short_side).collect()))
}

impl Transcoder {
    pub fn new(settings: Transcoding) -> Self {
        Self { settings, running: Mutex::default(), started: Notify::new() }
    }

    fn running(&self) -> MutexGuard<'_, HashMap<Stream, Transcode>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The limit allows a lower quality of this room.
    fn has_space(&self, running: &HashMap<Stream, Transcode>, room: Uuid) -> bool {
        let rooms: HashSet<Uuid> = running.keys().map(|stream| stream.room).collect();
        rooms.contains(&room) || rooms.len() < self.settings.limit
    }

    pub fn count(&self) -> usize {
        self.running().len()
    }

    /// The lower qualities that can be watched now.
    pub fn qualities(&self, store: &Store, room: &Room) -> Vec<u32> {
        let qualities = source(store, room).map(|(_, qualities)| qualities).unwrap_or_default();
        if self.has_space(&self.running(), room.id) { qualities } else { vec![] }
    }

    /// Starts a lower quality, unless it runs already, and waits for its picture.
    pub async fn start(self: &Arc<Self>, store: &Store, stream: Stream) -> Result<(), ApiError> {
        let room = store.room(stream.room).ok_or(ApiError::NO_ROOM)?;
        let (publisher, qualities) = source(store, &room).ok_or(UNAVAILABLE)?;
        let quality = stream.quality.filter(|quality| qualities.contains(quality)).ok_or(UNAVAILABLE)?;
        let mut has_picture = {
            let mut running = self.running();
            if !self.has_space(&running, room.id) {
                return Err(BUSY);
            }
            let transcode = running.entry(stream).or_insert_with(|| self.launch(stream, quality, publisher));
            transcode.watched = Instant::now();
            transcode.has_picture.subscribe()
        };
        has_picture.wait_for(|has_picture| *has_picture).await.map(drop).map_err(|_| UNAVAILABLE)
    }

    fn launch(self: &Arc<Self>, stream: Stream, quality: u32, publisher: String) -> Transcode {
        let (key, stop, now) = (random_secret(), CancellationToken::new(), Instant::now());
        let transcode = Transcode {
            key_hash: hash(&key),
            publisher,
            started: now,
            watched: now,
            has_picture: watch::Sender::new(false),
            _process: stop.clone().drop_guard(),
        };
        tracing::info!(%stream, "transcode started");
        self.started.notify_one();
        let transcoder = self.clone();
        tokio::spawn(async move {
            let command = transcoder.command(stream, quality, &key);
            if let Some(result) = stop.run_until_cancelled(run_ffmpeg(command)).await {
                match result {
                    Ok(_) => tracing::info!(%stream, "transcode ended by itself"),
                    Err(error) => {
                        let error = error.to_string().replace(&key, "***");
                        tracing::warn!(%stream, error, "transcode failed");
                    }
                }
                let mut running = transcoder.running();
                if running.get(&stream).is_some_and(|transcode| transcode.key_hash == hash(&key)) {
                    running.remove(&stream);
                }
            }
        });
        transcode
    }

    fn command(&self, stream: Stream, quality: u32, key: &str) -> Command {
        let Transcoding { ffmpeg, rtmp_url, .. } = &self.settings;
        let address =
            |stream: Stream| format!("{rtmp_url}/{}/{stream}?{}transcoder={key}", stream.app(), stream.vhost_parameter());
        let rate = if quality == 720 { "2000k" } else { "900k" };
        // The short side gets the size of the quality
        let scale = format!("scale='if(gt(iw,ih),-2,{quality})':'if(gt(iw,ih),{quality},-2)'");
        let mut command = Command::new("nice");
        command.args(["-n", "10"]).arg(ffmpeg);
        // Looks at the input only briefly. More threads cost more time altogether, and one keeps up easily
        command.args(["-nostdin", "-v", "error", "-flags", "low_delay"]);
        command.args(["-probesize", "500k", "-analyzeduration", "500k", "-threads", "1", "-i", &address(stream.room.into())]);
        command.args(["-map", "0:v:0", "-map", "0:a:0?", "-c:a", "copy", "-filter_threads", "1", "-vf", &scale, "-fpsmax", "30"]);
        command.args(["-c:v", "libx264", "-threads", "1", "-preset", "veryfast", "-tune", "zerolatency", "-pix_fmt", "yuv420p"]);
        // Key frames come by time, because the number of pictures per second may change
        command.args(["-bf", "0", "-g", "600", "-sc_threshold", "0", "-force_key_frames", "expr:gte(t,n_forced*2)"]);
        command.args(["-b:v", rate, "-maxrate", rate, "-bufsize", rate]);
        command.args(["-f", "flv", "-flvflags", "no_duration_filesize", &address(stream)]);
        command
    }

    /// The process with this key may publish this stream.
    pub(crate) fn may_publish(&self, stream: Stream, key: &str) -> bool {
        self.running().get(&stream).is_some_and(|transcode| transcode.key_hash == hash(key))
    }

    /// The process with this key may read the original of this room.
    pub(crate) fn may_read(&self, room: Uuid, key: &str) -> bool {
        let key_hash = hash(key);
        self.running().iter().any(|(stream, transcode)| stream.room == room && transcode.key_hash == key_hash)
    }

    /// Notes that somebody watches a stream, and tells whether it is there. The original always counts as there.
    pub(crate) fn watched(&self, stream: Stream) -> bool {
        let mut running = self.running();
        let transcode = running.get_mut(&stream);
        let is_running = transcode.is_some();
        if let Some(transcode) = transcode {
            transcode.watched = Instant::now();
        }
        stream.quality.is_none() || is_running
    }

    /// Stops what nobody needs, until `stop`, and then everything.
    pub async fn run(&self, store: &Store, media: &impl Delivery, stop: &CancellationToken) {
        while !stop.is_cancelled() {
            self.check(store, media).await;
            let is_starting = self.running().values().any(|transcode| !*transcode.has_picture.borrow());
            let pause = async {
                if is_starting {
                    sleep(INTERVAL_WHILE_STARTING).await;
                } else {
                    let _ = timeout(INTERVAL, self.started.notified()).await;
                }
            };
            stop.run_until_cancelled(pause).await;
        }
        self.running().clear();
    }

    async fn check(&self, store: &Store, media: &impl Delivery) {
        self.running().retain(|stream, transcode| {
            let source = store.room(stream.room).and_then(|room| source(store, &room));
            let is_same = source.is_some_and(|(publisher, qualities)| {
                publisher == transcode.publisher && stream.quality.is_some_and(|quality| qualities.contains(&quality))
            });
            if !is_same {
                tracing::info!(%stream, "transcode stopped, because its broadcast changed");
            }
            is_same
        });
        if self.count() == 0 {
            return;
        }
        let published = match media.transcodes().await {
            Ok(published) => Some(published),
            Err(error) => {
                tracing::warn!(%error, "viewers of lower qualities not counted, will retry");
                None
            }
        };
        self.running().retain(|stream, transcode| {
            if let Some(transcoded) = published.as_ref().and_then(|published| published.get(&stream.to_string())) {
                if transcoded.has_picture {
                    transcode.has_picture.send_if_modified(|has_picture| !std::mem::replace(has_picture, true));
                }
                if transcoded.viewers > 0 {
                    transcode.watched = Instant::now();
                }
            }
            if !*transcode.has_picture.borrow() && transcode.started.elapsed() > self.settings.start_within {
                tracing::warn!(%stream, "transcode stopped, because it has no picture");
                return false;
            }
            let is_needed = published.is_none() || transcode.watched.elapsed() < self.settings.keep;
            if !is_needed {
                tracing::info!(%stream, "transcode stopped without viewers");
            }
            is_needed
        });
    }
}

/// Runs until FFmpeg ends and gives its output, and kills it when this is dropped.
pub(crate) async fn run_ffmpeg(mut command: Command) -> io::Result<Vec<u8>> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).spawn()?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let output = async {
        let mut output = Vec::new();
        if let Some(mut stdout) = stdout {
            stdout.read_to_end(&mut output).await?;
        }
        io::Result::Ok(output)
    };
    let errors = async {
        let mut last = VecDeque::new();
        if let Some(errors) = stderr {
            // It may report a damaged picture now and then for hours
            let mut lines = BufReader::new(errors).split(b'\n');
            while let Some(line) = lines.next_segment().await? {
                last.push_back(String::from_utf8_lossy(&line).into_owned());
                if last.len() > ERROR_LINES {
                    last.pop_front();
                }
            }
        }
        Ok(last)
    };
    let (output, last) = tokio::try_join!(output, errors)?;
    let status = child.wait().await?;
    if status.success() { Ok(output) } else { Err(io::Error::other(format!("{status}: {}", Vec::from(last).join("; ")))) }
}
