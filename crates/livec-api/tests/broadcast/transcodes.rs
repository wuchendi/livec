//! Lower qualities, with a fake FFmpeg.

use std::{fs, path::Path as FilePath};

use futures_util::future::join_all;
use tokio::task::JoinHandle;

use super::*;

const FAKE_FFMPEG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-transcoder.sh");

/// A live room `room` of the streamer `ann`, with a running transcoder.
pub struct Low {
    pub app: Arc<App>,
    pub media: FakeMedia,
    pub reconciler: Reconciler<FakeMedia, FakeStage>,
    pub room: Uuid,
    broadcast: Uuid,
    dir: TempDir,
    running: JoinHandle<()>,
}

impl Drop for Low {
    fn drop(&mut self) {
        self.running.abort();
    }
}

impl Low {
    pub async fn new(pool: PgPool, change: impl FnOnce(&mut Transcoding)) -> Self {
        let dir = TempDir::new().unwrap();
        // It writes beside the name that it is called by
        let ffmpeg = dir.path().join("ffmpeg");
        std::os::unix::fs::symlink(FAKE_FFMPEG, &ffmpeg).unwrap();
        let mut config = config("/nonexistent".as_ref(), "http://127.0.0.1:9");
        config.transcoding.ffmpeg = ffmpeg;
        change(&mut config.transcoding);
        let app = app_from(pool, config).await;
        let ann = add_user(&app, "ann", Role::Streamer).await;
        let (room, broadcast) = add_live(&app.store, ann, Mode::Cohost).await;
        let media = FakeMedia::default();
        *media.players.lock().unwrap() = Some(vec![]);
        let reconciler = Reconciler::new(app.store.clone(), media.clone(), FakeStage::default(), "rtmp://srs/live".into());
        let running = {
            let (app, media) = (app.clone(), media.clone());
            tokio::spawn(async move { app.transcoder.run(&app.store, &media, &app.stop).await })
        };
        let mut low = Self { app, media, reconciler, room, broadcast, dir, running };
        low.sources(&[(room, "c", Some(1080))]).await;
        low
    }

    /// Sets what the media server has as broadcasts, with the short sides of their pictures.
    async fn sources(&mut self, sources: &[(Uuid, &str, Option<u32>)]) {
        let stream = |client: &str, short_side| LiveStream { client_id: client.into(), short_side };
        let streams = sources.iter().map(|(room, client, short_side)| (room.to_string(), stream(client, *short_side)));
        *self.media.streams.lock().unwrap() = Some(streams.collect());
        self.reconciler.round().await.unwrap();
    }

    pub fn stream(&self, quality: u32) -> Stream {
        Stream { room: self.room, quality: Some(quality) }
    }

    /// The media server has the picture of a lower quality.
    pub fn show(&self, stream: Stream, viewers: usize) {
        self.media.transcodes.lock().unwrap().insert(stream.to_string(), Transcoded { has_picture: true, viewers });
    }

    pub fn list(&self, client: &str, stream: Stream) {
        let player = Player { client_id: client.into(), stream: stream.to_string(), is_settled: true };
        self.media.players.lock().unwrap().get_or_insert_default().push(player);
    }

    /// Every start of FFmpeg: its process and the two addresses.
    fn starts(&self) -> Vec<[String; 3]> {
        let text = fs::read_to_string(self.dir.path().join("starts")).unwrap_or_default();
        text.lines().map(|line| line.split(' ').map(String::from).collect::<Vec<_>>().try_into().unwrap()).collect()
    }

    /// The key of the last start.
    pub async fn key(&self) -> String {
        until(|| !self.starts().is_empty()).await;
        self.starts().last().unwrap()[1].split_once("transcoder=").unwrap().1.to_owned()
    }

    async fn ask(&self, stream: Stream) -> (StatusCode, Value) {
        let path = format!("/api/rooms/{}/playback/{}", stream.room, stream.quality.unwrap());
        send(&self.app, "POST", &path, "", json!({})).await
    }

    /// Asks for a lower quality that does not run yet, and gives its process.
    async fn start(&self, stream: Stream) -> String {
        let before = self.starts().len();
        assert_eq!(self.ask(stream).await.0, StatusCode::OK);
        until(|| self.starts().len() > before).await;
        assert_eq!(self.starts().len(), before + 1);
        self.starts()[before][0].clone()
    }

    async fn qualities(&self, room: Uuid) -> Value {
        send(&self.app, "GET", &format!("/api/rooms/{room}"), "", json!({})).await.1["qualities"].take()
    }

    /// Sends a callback as the client `ffmpeg`, and tells whether it is allowed.
    pub async fn connect(&self, action: &str, stream: Stream, param: String) -> bool {
        self.connect_as(action, [stream.vhost(), stream.app(), &stream.to_string()], param).await
    }

    async fn connect_as(&self, action: &str, [vhost, app, stream]: [&str; 3], param: String) -> bool {
        let hook =
            json!({ "action": action, "client_id": "ffmpeg", "vhost": vhost, "app": app, "stream": stream, "param": param });
        let request = Request::post("/hooks/srs?secret=hook").header("content-type", "application/json");
        let response = internal_router(self.app.clone()).oneshot(request.body(Body::from(hook.to_string())).unwrap());
        let body = to_bytes(response.await.unwrap().into_body(), 1000).await.unwrap();
        serde_json::from_slice::<Value>(&body).unwrap()["code"] == 0
    }

    /// Waits until this many lower qualities run and nothing is left of the process.
    async fn stopped(&self, process: &str, left: usize) {
        let is_gone = || !FilePath::new("/proc").join(process).join("exe").exists();
        until(|| self.app.transcoder.count() == left && is_gone()).await;
    }

    fn status(&self) -> Status {
        self.app.store.room(self.room).unwrap().status.unwrap()
    }
}

async fn until(happened: impl Fn() -> bool) {
    let wait = async {
        while !happened() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), wait).await.unwrap();
}

fn refused(code: &str) -> (StatusCode, Value) {
    (StatusCode::CONFLICT, json!({ "error": code }))
}

#[sqlx::test]
async fn many_viewers_share_one_start(pool: PgPool) {
    let low = Low::new(pool, |_| {}).await;
    let (room, stream) = (low.room, low.stream(720));
    assert_eq!(low.qualities(room).await, json!([720, 480]));
    let picture = async {
        until(|| !low.starts().is_empty()).await;
        assert_eq!(low.app.transcoder.count(), 1);
        low.show(stream, 0);
    };
    let (answers, ()) = tokio::join!(join_all((0..20).map(|_| low.ask(stream))), picture);
    for (status, playback) in &answers {
        assert_eq!(*status, StatusCode::OK, "{playback}");
        let (flv, whep) = (playback["flv"].as_str().unwrap(), playback["whep"].as_str().unwrap());
        assert!(flv.starts_with(&format!("/low/{room}-720.flv?vhost=low&exp=")), "{flv}");
        assert!(whep.starts_with(&format!("/rtc/v1/whep/?app=low&stream={room}-720&vhost=low&exp=")), "{whep}");
        assert!(playback["hls"].as_str().unwrap().starts_with(&format!("/low/{room}-720/")));
    }
    assert_eq!(low.ask(stream).await.0, StatusCode::OK, "while it runs");
    let key = low.key().await;
    let addresses =
        [format!("rtmp://srs/live/{room}?transcoder={key}"), format!("rtmp://srs/low/{stream}?vhost=low&transcoder={key}")];
    let starts = low.starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0][1..], addresses);
    assert_eq!(measured(&metrics(&low.app).await, "livec_transcodes"), Some(1));

    low.app.stop.cancel();
    low.stopped(&starts[0][0], 0).await;
}

#[sqlx::test]
async fn only_qualities_below_the_source_are_offered(pool: PgPool) {
    let mut low = Low::new(pool, |_| {}).await;
    let room = low.room;
    for (short_side, qualities) in
        [(Some(721), json!([720, 480])), (Some(720), json!([480])), (Some(480), json!([])), (None, json!([]))]
    {
        low.sources(&[(room, "c", short_side)]).await;
        assert_eq!(low.qualities(room).await, qualities, "{short_side:?}");
    }
    assert_eq!(low.ask(low.stream(480)).await, refused("quality_unavailable"));
    low.sources(&[(room, "c", Some(1080))]).await;
    assert_eq!(low.ask(low.stream(360)).await, refused("quality_unavailable"));
    low.app.store.publisher_lost(room, "c").await.unwrap();
    assert_eq!((low.qualities(room).await, low.status()), (json!([]), Status::Interrupted));
    assert_eq!(low.ask(low.stream(720)).await, refused("quality_unavailable"));
    assert!(low.starts().is_empty());
}

#[sqlx::test]
async fn the_limit_counts_broadcasts(pool: PgPool) {
    let mut low = Low::new(pool, |transcoding| transcoding.limit = 1).await;
    let bob = add_user(&low.app, "bob", Role::Streamer).await;
    let (other, _) = add_live(&low.app.store, bob, Mode::Standard).await;
    low.sources(&[(low.room, "c", Some(1080)), (other, "c", Some(1080))]).await;
    assert_eq!(low.qualities(other).await, json!([720, 480]));

    low.show(low.stream(720), 1);
    low.show(low.stream(480), 1);
    low.start(low.stream(720)).await;
    assert_eq!((low.qualities(low.room).await, low.qualities(other).await), (json!([720, 480]), json!([])));
    let stream = Stream { room: other, quality: Some(720) };
    assert_eq!(low.ask(stream).await, refused("quality_busy"));
    low.start(low.stream(480)).await;

    assert!(low.app.store.publisher_lost(low.room, "c").await.unwrap());
    until(|| low.app.transcoder.count() == 0).await;
    low.show(stream, 0);
    low.start(stream).await;
}

#[sqlx::test]
async fn without_a_limit_there_are_no_lower_qualities(pool: PgPool) {
    let low = Low::new(pool, |transcoding| transcoding.limit = 0).await;
    assert_eq!(low.qualities(low.room).await, json!([]));
    assert_eq!(low.ask(low.stream(480)).await, refused("quality_busy"));
}

#[sqlx::test]
async fn a_transcode_stops_after_its_last_viewer(pool: PgPool) {
    let low = Low::new(pool, |transcoding| transcoding.keep = Duration::from_millis(1500)).await;
    let stream = low.stream(720);
    low.show(stream, 1);
    let process = low.start(stream).await;
    let (_, playback) = low.ask(stream).await;
    sleep(Duration::from_millis(3000)).await;
    assert_eq!(low.app.transcoder.count(), 1, "a connection counts");
    low.show(stream, 0);
    for _ in 0..6 {
        sleep(Duration::from_millis(500)).await;
        let request = Request::get("/authorize/files").header("x-forwarded-uri", playback["hls"].as_str().unwrap());
        let response = internal_router(low.app.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
    assert_eq!(low.app.transcoder.count(), 1, "HLS counts");
    low.stopped(&process, 0).await;
    assert_eq!(low.status(), Status::Live);

    // An address from before opens nothing until somebody asks again
    let query = playback["flv"].as_str().unwrap().split_once('?').unwrap().1;
    assert!(!low.connect("on_play", stream, format!("?{query}")).await);
    low.start(stream).await;
    assert!(low.connect("on_play", stream, format!("?{query}")).await);
}

#[sqlx::test]
async fn a_transcode_stops_when_its_source_changes(pool: PgPool) {
    let mut low = Low::new(pool, |_| {}).await;
    let (room, stream) = (low.room, low.stream(720));
    low.show(stream, 1);
    for sources in [[(room, "c", Some(720))], [(room, "d", Some(1080))]] {
        low.sources(&[(room, "c", Some(1080))]).await;
        let process = low.start(stream).await;
        low.sources(&sources).await;
        low.stopped(&process, 0).await;
    }
    low.sources(&[(room, "c", Some(1080))]).await;
    let process = low.start(stream).await;
    let owner = low.app.store.room(room).unwrap().owner_id.unwrap();
    low.app.store.end_broadcast(room, &by(owner)).await.unwrap().unwrap();
    low.stopped(&process, 0).await;
}

#[sqlx::test]
async fn a_failed_transcode_leaves_the_broadcast_alone(pool: PgPool) {
    let mut low = Low::new(pool, |transcoding| transcoding.start_within = Duration::from_secs(1)).await;
    let stream = low.stream(720);
    let broken = low.dir.path().join("broken");
    fs::write(&broken, "").unwrap();
    assert_eq!(low.ask(stream).await, refused("quality_unavailable"));
    assert_eq!((low.app.transcoder.count(), low.starts().len()), (0, 1), "no restart by itself");
    fs::remove_file(broken).unwrap();
    assert_eq!(low.ask(stream).await, refused("quality_unavailable"), "without a picture");
    low.stopped(&low.starts()[1][0], 0).await;

    low.show(stream, 1);
    let process = low.start(stream).await;
    assert!(std::process::Command::new("sh").args(["-c", &format!("kill -9 {process}")]).status().unwrap().success());
    low.stopped(&process, 0).await;
    low.start(stream).await;

    low.reconciler.round().await.unwrap();
    assert_eq!(low.status(), Status::Live);
    assert!(low.media.disconnected.lock().unwrap().is_empty());
}

#[sqlx::test]
async fn only_the_service_publishes_lower_qualities(pool: PgPool) {
    let low = Low::new(pool, |_| {}).await;
    let (original, stream, id) = (Stream::from(low.room), low.stream(720), low.room.to_string());
    let old = "0".repeat(64);
    assert!(!low.connect("on_publish", stream, format!("?vhost=low&transcoder={old}")).await, "nothing runs");
    low.show(stream, 0);
    low.show(low.stream(480), 0);
    low.start(stream).await;
    let key = low.key().await;
    let param = format!("?vhost=low&transcoder={key}");
    assert!(low.connect("on_publish", stream, param.clone()).await);

    low.app.store.set_stream_key(low.room, "key", None).await.unwrap();
    for wrong in [
        String::new(),
        "?vhost=low&transcoder=".into(),
        format!("?vhost=low&transcoder={old}"),
        format!("?transcoder={key}"),
        format!("{param}&vhost=low"),
        format!("{param}&key=key"),
        "?vhost=low&key=key".into(),
        "?vhost=low&composite=composite".into(),
    ] {
        assert!(!low.connect("on_publish", stream, wrong.clone()).await, "{wrong}");
    }
    assert!(!low.connect("on_publish", low.stream(480), param.clone()).await, "another quality");
    let other = Stream { room: Uuid::new_v4(), ..stream };
    assert!(!low.connect("on_publish", other, param.clone()).await, "another room");
    let name = stream.to_string();
    for names in
        [[VHOST, "low", &*name], ["low", "live", &*name], [VHOST, "live", &*name], ["low", "live", &*id], ["low", "low", &*id]]
    {
        for param in [&param, &format!("?transcoder={key}"), "?key=key", "?vhost=low&key=key"] {
            assert!(!low.connect_as("on_publish", names, param.to_owned()).await, "{names:?} with {param}");
        }
    }

    // The key also opens the original of this room, and nothing else
    let read = format!("?transcoder={key}");
    assert!(low.connect("on_play", original, read.clone()).await);
    assert!(!low.connect("on_publish", original, read.clone()).await);
    assert!(!low.connect("on_play", Uuid::new_v4().into(), read.clone()).await);
    assert!(!low.connect("on_play", stream, param.clone()).await);
    for wrong in ["?transcoder=".into(), format!("?transcoder={old}"), format!("{read}&user=a"), format!("&{read}")] {
        assert!(!low.connect("on_play", original, wrong.clone()).await, "{wrong}");
    }

    // Its end is not the end of the broadcast
    assert!(low.connect("on_unpublish", stream, param.clone()).await);
    assert_eq!((low.status(), low.app.store.room(low.room).unwrap().broadcast_id), (Status::Live, Some(low.broadcast)));
    assert!(low.app.store.publisher_lost(low.room, "c").await.unwrap(), "the publisher is still the same");
    until(|| low.app.transcoder.count() == 0).await;
    assert!(!low.connect("on_publish", stream, param).await, "the key ends with its process");
    assert!(!low.connect("on_play", original, read).await);
}

#[sqlx::test]
async fn an_address_plays_one_quality(pool: PgPool) {
    let low = Low::new(pool, |_| {}).await;
    let streams = [low.room.into(), low.stream(720), low.stream(480)];
    for stream in &streams[1..] {
        low.show(*stream, 0);
        assert_eq!(low.ask(*stream).await.0, StatusCode::OK);
    }
    for own in streams {
        let query = low.app.signer.query(own, "", unix_now() + 60);
        for played in streams {
            for param in [
                format!("?{}{query}", played.vhost_parameter()),
                format!("app={}&stream={played}&{}{query}", played.app(), played.vhost_parameter()),
            ] {
                assert_eq!(low.connect("on_play", played, param.clone()).await, own == played, "{own} as {played}: {param}");
            }
        }
    }
    let query = low.app.signer.query(streams[1], "", unix_now() + 60);
    for wrong in [format!("?{query}"), format!("?{query}&vhost=low"), format!("?vhost=low&{query}&vhost=low")] {
        assert!(!low.connect("on_play", streams[1], wrong.clone()).await, "{wrong}");
    }
}
