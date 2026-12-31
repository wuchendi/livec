#![allow(clippy::unwrap_used, reason = "tests stop at the first failure")]

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

use livec_api::{
    kit::credential::unix_now,
    metrics::Metrics,
    modules::{
        account::{Role, User},
        broadcast::PublishCredential,
        recording::{Exporter, Exporting, FileState, Media, NewClip, Range, Recorder},
        room::{Changed, Mode},
    },
    store::Store,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Writes one segment of 2.5 s; the input can make it slow or let it fail.
const FAKE_FFMPEG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-ffmpeg.sh");

/// The user as the one who does something.
fn by(id: Uuid) -> User {
    User { id, username: "owner".into(), role: Role::Streamer }
}

/// Waits for something that happens beside the test.
async fn until(happened: impl Fn() -> bool) {
    let wait = async {
        while !happened() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(5), wait).await.unwrap();
}

/// Waits until the fake FFmpeg works on a slow file, and gives its directory in `/proc`.
async fn slow_process(input: &Path) -> PathBuf {
    let file = format!("{}.pid", input.display());
    let read = || fs::read_to_string(&file).unwrap_or_default();
    until(|| read().ends_with('\n')).await;
    Path::new("/proc").join(read().trim())
}

/// How often the fake FFmpeg was started for a file.
fn starts(input: &Path) -> usize {
    fs::read_to_string(format!("{}.starts", input.display())).unwrap_or_default().lines().count()
}

fn set_age(path: &Path, seconds: u64) {
    fs::File::open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(seconds)).unwrap();
}

struct Setup {
    recorder: Recorder,
    room: Uuid,
    broadcast: Uuid,
    dir: TempDir,
}

impl Setup {
    /// A broadcast that was live for 100 s and ended just now.
    async fn new(pool: PgPool) -> Self {
        let dir = TempDir::new().unwrap();
        let store = Store::open(pool).await.unwrap();
        let owner = store.create_user("owner", "password", Role::Streamer, None).await.unwrap().unwrap();
        let room = store.create_room(owner, "room", Mode::Standard, "", None).await.unwrap();
        store.set_stream_key(room, "key", None).await.unwrap();
        let broadcast = store.create_broadcast(room, None).await.unwrap().unwrap();
        store.accept_publisher(room, "c", PublishCredential::StreamKey("key")).await.unwrap();
        store.picture_seen(broadcast, "c").await.unwrap();
        store.end_broadcast(room, &by(owner)).await.unwrap();
        sqlx::query("UPDATE broadcasts SET created_at = created_at - interval '100 s', live_at = live_at - interval '99 s'")
            .execute(&store.pool)
            .await
            .unwrap();
        Self {
            recorder: Recorder {
                store,
                directory: dir.path().into(),
                ffmpeg: FAKE_FFMPEG.into(),
                keep_days: 30,
                time_limit: Duration::from_secs(20),
                retry_after: Duration::ZERO,
                failures: Mutex::default(),
            },
            room,
            broadcast,
            dir,
        }
    }

    /// Writes a recorded file that started and last changed at the given ages in seconds.
    fn record(&self, started: u64, changed: u64, suffix: &str, content: &str) -> PathBuf {
        let start = SystemTime::now() - Duration::from_secs(started);
        let name = start.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
        let path = self.dir.path().join(format!("raw/{}/{name}.flv{suffix}", self.room));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        set_age(&path, changed);
        path
    }

    async fn prepare(&self) {
        self.recorder.prepare_replays(&CancellationToken::new()).await.unwrap();
    }

    async fn clean(&self) -> bool {
        self.recorder.clean(&CancellationToken::new()).await
    }

    /// Prepares and cleans up, one after the other.
    async fn round(&self) {
        self.prepare().await;
        assert!(self.clean().await);
    }

    /// Starts both loops with a recorder of their own.
    fn run(&self, stop: &CancellationToken) -> tokio::task::JoinHandle<()> {
        let Recorder { store, directory, ffmpeg, keep_days, time_limit, retry_after, .. } = &self.recorder;
        let recorder = Recorder {
            store: store.clone(),
            directory: directory.clone(),
            ffmpeg: ffmpeg.clone(),
            keep_days: *keep_days,
            time_limit: *time_limit,
            retry_after: *retry_after,
            failures: Mutex::default(),
        };
        tokio::spawn(recorder.run(stop.clone()))
    }

    async fn execute(&self, sql: &'static str) {
        sqlx::raw_sql(sql).execute(&self.recorder.store.pool).await.unwrap();
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.recorder.store.pool).await.unwrap()
    }

    /// Adds another broadcast that was live and ended some hours ago.
    async fn add_broadcast(&self, hours: i32) -> Uuid {
        let id = Uuid::new_v4();
        let sql = "INSERT INTO broadcasts (id, room_id, status, created_at, live_at, ended_at)
                   SELECT $1, $2, 'ended', at, at, at FROM (SELECT now() - make_interval(hours => $3) AS at) t";
        sqlx::query(sql).bind(id).bind(self.room).bind(hours).execute(&self.recorder.store.pool).await.unwrap();
        id
    }

    /// Lets the broadcast begin 2 h earlier, so that its end can move.
    async fn begin_earlier(&self) {
        self.execute("UPDATE broadcasts SET created_at = created_at - interval '2 h', live_at = live_at - interval '2 h'").await;
    }

    /// Moves the end so far back that failed parts are given up.
    async fn give_up(&self) {
        self.execute("UPDATE broadcasts SET ended_at = ended_at - interval '61 min'").await;
    }

    /// Lists the published files.
    fn published(&self) -> Vec<String> {
        let entries = fs::read_dir(self.ready("")).unwrap();
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// Makes clips and MP4 files with the settings of the recorder.
    fn exporter(&self) -> Exporter {
        self.exporter_with(0)
    }

    fn exporter_with(&self, reserve: u64) -> Exporter {
        let Recorder { directory, ffmpeg, time_limit, .. } = &self.recorder;
        let (directory, ffmpeg) = (directory.clone(), ffmpeg.clone());
        Exporter::new(Exporting { directory, ffmpeg, time_limit: *time_limit, reserve })
    }

    /// Lets the exporter make what waits, one clip and one MP4 file in each round.
    async fn export(&self, exporter: &Exporter) {
        while exporter.round(&self.recorder.store, &CancellationToken::new()).await.unwrap() {}
    }

    /// Stores the broadcast as a replay. Each text of a part is a segment of 6 s.
    async fn add_replay(&self, parts: &[&[&str]]) -> Media {
        fs::create_dir_all(self.ready("")).unwrap();
        let mut playlist = String::from("#EXTM3U\n");
        for (index, part) in parts.iter().enumerate() {
            playlist += if index > 0 { "#EXT-X-DISCONTINUITY\n" } else { "" };
            for (number, text) in part.iter().enumerate() {
                let name = format!("{index}-{number:05}.ts");
                fs::write(self.ready(&name), format!("{text:<188}")).unwrap();
                playlist += &format!("#EXTINF:6.000000,\n{name}\n");
            }
        }
        fs::write(self.ready("index.m3u8"), playlist + "#EXT-X-ENDLIST\n").unwrap();
        let broadcast = self.recorder.store.unrecorded_broadcasts().await.unwrap().remove(0);
        let segments = i64::try_from(parts.iter().map(|part| part.len()).sum::<usize>()).unwrap();
        self.recorder.store.save_recording(&broadcast, Some(segments * 6000), 0).await.unwrap();
        Media::Replay(self.broadcast)
    }

    async fn add_clip(&self, start_ms: i64, end_ms: i64) -> Uuid {
        let store = &self.recorder.store;
        match store.create_clip(self.room, self.broadcast, "clip", Range { start_ms, end_ms }, None).await.unwrap() {
            NewClip::Added(id) => id,
            refused => unreachable!("{refused:?}"),
        }
    }

    /// The length of each clip and whether it failed, in the order of their starts.
    async fn clips(&self) -> Vec<(Option<i64>, bool)> {
        let replays = self.recorder.store.recordings(self.room).await.unwrap();
        replays.iter().flat_map(|replay| &replay.clips).map(|clip| (clip.duration_ms, clip.is_failed)).collect()
    }

    /// Lists a directory of the volume, in order, without what the fake FFmpeg adds.
    fn list(&self, directory: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.dir.path().join(directory)) else { return vec![] };
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.retain(|name| !name.ends_with(".starts"));
        names.sort();
        names
    }

    /// Checks that a failed attempt left only the recorded files.
    async fn assert_waiting(&self) {
        assert_eq!(self.count("SELECT count(*) FROM recordings").await, 0);
        assert!(fs::read_dir(self.dir.path().join("ready")).unwrap().next().is_none());
    }

    /// Adds a replay whose retention period is over, and gives its directory, which does not exist yet.
    async fn add_expired(&self) -> PathBuf {
        let id = self.add_broadcast(31 * 24).await;
        let sql = "INSERT INTO recordings (broadcast_id, duration_ms) VALUES ($1, 1)";
        sqlx::query(sql).bind(id).execute(&self.recorder.store.pool).await.unwrap();
        fs::create_dir_all(self.dir.path().join("ready")).unwrap();
        self.dir.path().join(format!("ready/{id}"))
    }

    /// Lets every new audit entry fail.
    async fn refuse_audit_entries(&self) {
        self.execute(
            "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'refused'; END $$;
             CREATE TRIGGER refuse BEFORE INSERT ON audit_log EXECUTE FUNCTION refuse()",
        )
        .await;
    }

    async fn accept_audit_entries(&self) {
        self.execute("DROP FUNCTION refuse() CASCADE").await;
    }

    /// Deletes the room while its part with the given index is converted, and cleans up before and after the end of that.
    async fn delete_room_during_conversion(&self, index: usize) {
        let segment = self.dir.path().join(format!("ready/{}.tmp/{index}-00000.ts", self.broadcast));
        let delete = async {
            until(|| segment.exists()).await;
            assert_eq!(self.recorder.store.delete_room(self.room, None).await.unwrap(), Changed::Yes);
            assert!(self.clean().await);
        };
        tokio::join!(self.prepare(), delete);
        self.round().await;
        assert!(fs::read_dir(self.dir.path().join("raw")).unwrap().next().is_none());
        assert!(fs::read_dir(self.dir.path().join("ready")).unwrap().next().is_none());
    }

    /// The value of a measurement without labels in `/metrics`.
    fn measured(&self, name: &str) -> Option<u64> {
        let store = &self.recorder.store;
        let metrics = Metrics::new(store.refresh_seconds.clone(), store.background.clone());
        let text = metrics.render(&HashMap::new(), 0, 0).unwrap();
        text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' ')?.parse().ok())
    }

    fn failures(&self) -> Option<u64> {
        self.measured("livec_replay_failures_total")
    }

    async fn durations(&self) -> Vec<Option<i64>> {
        self.recorder.store.recordings(self.room).await.unwrap().iter().map(|r| r.duration_ms).collect()
    }

    fn ready(&self, file: &str) -> PathBuf {
        self.dir.path().join(format!("ready/{}/{file}", self.broadcast))
    }

    /// The text of the recorded file that a published segment was made from.
    fn text(&self, segment: &str) -> String {
        fs::read_to_string(self.ready(segment)).unwrap().trim_end().into()
    }

    /// Audit entries about replays, oldest first.
    async fn audited(&self) -> Vec<(String, Option<Value>)> {
        let (entries, _) = self.recorder.store.audit_log(1, Some("replay"), None).await.unwrap();
        entries.into_iter().rev().map(|entry| (entry.action, entry.detail)).collect()
    }

    async fn age_everything(&self, days: i32) {
        sqlx::query("UPDATE broadcasts SET ended_at = ended_at - make_interval(days => $1)")
            .bind(days)
            .execute(&self.recorder.store.pool)
            .await
            .unwrap();
    }
}

#[sqlx::test]
async fn joins_all_parts_in_order(pool: PgPool) {
    let s = Setup::new(pool).await;
    let second = s.record(40, 1, "", "second");
    let first = s.record(90, 50, "", "first");
    let earlier = s.record(500, 400, "", "earlier broadcast");
    s.round().await;

    assert_eq!(s.durations().await, [Some(5000)]);
    let playlist = fs::read_to_string(s.ready("index.m3u8")).unwrap();
    assert!(playlist.contains("0-00000.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:2.500000,\n1-00000.ts\n#EXT-X-ENDLIST"), "{playlist}");
    assert!(playlist.contains("#EXT-X-TARGETDURATION:3\n"));
    assert_eq!(s.text("0-00000.ts"), "first");
    assert!(!first.exists() && !second.exists());
    assert!(earlier.exists(), "files of other broadcasts stay");
}

#[sqlx::test]
async fn waits_for_open_files_and_uses_abandoned_ones(pool: PgPool) {
    let s = Setup::new(pool).await;
    let open = s.record(90, 1, ".tmp", "open");
    s.round().await;
    assert_eq!(s.durations().await, [None], "still being prepared");

    set_age(&open, 61);
    s.round().await;
    assert_eq!(s.durations().await, [Some(2500)]);
}

#[sqlx::test]
async fn repeats_a_failed_part(pool: PgPool) {
    let s = Setup::new(pool).await;
    let parts = [s.record(90, 60, "", "first"), s.record(50, 30, "", "broken"), s.record(20, 1, "", "third")];
    s.round().await;
    s.assert_waiting().await;
    assert!(parts.iter().all(|part| part.exists()));
    assert_eq!(starts(&parts[2]), 0, "the attempt ends at the first failure");

    fs::write(&parts[1], "second").unwrap();
    s.round().await;
    assert_eq!(s.durations().await, [Some(7500)]);
    assert_eq!(["0-00000.ts", "1-00000.ts", "2-00000.ts"].map(|file| s.text(file)), ["first", "second", "third"]);
    assert!(parts.iter().all(|part| !part.exists()));
    assert_eq!(s.audited().await, [("replay.ready".into(), Some(json!({ "duration_ms": 7500 })))]);
}

#[sqlx::test]
async fn repeats_a_part_that_did_not_fit_on_the_disk(pool: PgPool) {
    let s = Setup::new(pool).await;
    let part = s.record(90, 50, "", "");
    s.record(40, 1, "", "second");
    for cut in ["empty playlist", "cut playlist", "empty segment", "cut segment", "missing segment"] {
        fs::write(&part, cut).unwrap();
        s.prepare().await;
        assert!(fs::read_dir(s.dir.path().join("ready")).unwrap().next().is_none(), "{cut}");
        s.assert_waiting().await;
    }
    fs::write(&part, "first").unwrap();
    s.prepare().await;
    assert_eq!(s.durations().await, [Some(5000)]);
    assert_eq!(["0-00000.ts", "1-00000.ts"].map(|file| s.text(file)), ["first", "second"]);
    assert!(!part.exists());
}

#[sqlx::test]
async fn gives_up_a_failed_part_after_an_hour(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.begin_earlier().await;
    let broken = [s.record(7290, 7250, "", "broken"), s.record(7200, 7150, "", "cut segment")];
    let good = s.record(7100, 7000, "", "good");
    s.round().await;
    s.assert_waiting().await;

    s.give_up().await;
    s.round().await;
    assert_eq!(s.durations().await, [Some(2500)]);
    assert!(broken.iter().all(|part| part.exists()) && !good.exists());
    assert_eq!(s.published(), ["2-00000.ts", "index.m3u8"]);
    let detail = json!({ "duration_ms": 2500, "missing_parts": 2 });
    assert_eq!(s.audited().await, [("replay.ready".into(), Some(detail))]);
}

#[sqlx::test]
async fn gives_up_a_broadcast_with_only_failed_parts(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.begin_earlier().await;
    let broken = s.record(7290, 7250, "", "broken");
    s.round().await;
    s.assert_waiting().await;

    s.give_up().await;
    s.round().await;
    assert!(s.durations().await.is_empty());
    assert!(broken.exists() && !s.ready("").exists());
    assert_eq!(s.audited().await, [("replay.fail".into(), Some(json!({ "missing_parts": 1 })))]);
}

#[sqlx::test]
async fn pauses_after_a_failed_attempt(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.recorder.retry_after = Duration::from_secs(3600);
    let broken = s.record(90, 1, "", "broken");
    s.prepare().await;
    assert_eq!(starts(&broken), 1);

    let other = s.add_broadcast(2).await;
    s.execute("UPDATE broadcasts SET created_at = created_at - interval '1 min' WHERE created_at = ended_at").await;
    s.record(7230, 7200, "", "other");
    s.prepare().await;
    assert_eq!(starts(&broken), 1);
    assert!(s.dir.path().join(format!("ready/{other}/index.m3u8")).exists());

    s.recorder.retry_after = Duration::ZERO;
    s.prepare().await;
    assert_eq!(starts(&broken), 2);
}

#[sqlx::test]
async fn forgets_failures_of_broadcasts_that_no_longer_wait(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.recorder.retry_after = Duration::from_secs(3600);
    s.record(90, 1, "", "broken");
    s.prepare().await;
    assert_eq!(s.recorder.failures.lock().unwrap().len(), 1);
    assert_eq!(s.recorder.store.delete_room(s.room, None).await.unwrap(), Changed::Yes);
    s.prepare().await;
    assert!(s.recorder.failures.lock().unwrap().is_empty());
}

#[sqlx::test]
async fn does_not_pause_without_a_failure(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.recorder.retry_after = Duration::from_secs(3600);
    s.prepare().await;
    let part = s.record(90, 1, ".tmp", "broken until deleted");
    s.prepare().await;
    assert_eq!(starts(&part), 0, "still open");

    set_age(&part, 61);
    let segment = s.dir.path().join(format!("ready/{}.tmp/0-00000.ts", s.broadcast));
    let delete = async {
        until(|| segment.exists()).await;
        fs::remove_file(&part).unwrap();
    };
    tokio::join!(s.prepare(), delete);

    let slow = s.record(80, 1, "", "slow");
    let stop = CancellationToken::new();
    let cancel = async {
        slow_process(&slow).await;
        stop.cancel();
    };
    let (result, ()) = tokio::join!(s.recorder.prepare_replays(&stop), cancel);
    result.unwrap();

    fs::write(&slow, "good").unwrap();
    s.prepare().await;
    assert_eq!(s.durations().await, [Some(2500)]);
}

#[sqlx::test]
async fn repeats_when_ffmpeg_cannot_be_started(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.begin_earlier().await;
    let part = s.record(7290, 7250, "", "good");
    s.recorder.ffmpeg = "/missing/ffmpeg".into();
    s.recorder.retry_after = Duration::from_secs(3600);
    s.prepare().await;
    s.assert_waiting().await;
    s.recorder.ffmpeg = FAKE_FFMPEG.into();
    s.prepare().await;
    assert_eq!(starts(&part), 0, "pause");

    s.recorder.ffmpeg = "/missing/ffmpeg".into();
    s.recorder.retry_after = Duration::ZERO;
    s.give_up().await;
    s.prepare().await;
    assert!(part.exists());
    assert_eq!(s.audited().await, [("replay.fail".into(), Some(json!({ "missing_parts": 1 })))]);
}

#[sqlx::test]
async fn leaves_out_parts_with_nothing_playable(pool: PgPool) {
    let s = Setup::new(pool).await;
    let empty = [s.record(90, 80, "", "no segments"), s.record(70, 60, "", "no playlist"), s.record(50, 30, "", "no frames")];
    s.record(20, 1, "", "good");
    s.round().await;
    assert_eq!(s.durations().await, [Some(2500)]);
    assert!(empty.iter().all(|part| part.exists()));
    assert_eq!(s.published(), ["3-00000.ts", "index.m3u8"]);
    assert_eq!(s.audited().await, [("replay.ready".into(), Some(json!({ "duration_ms": 2500 })))]);
}

#[sqlx::test]
async fn gives_up_after_an_hour_with_nothing_playable(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.recorder.retry_after = Duration::from_secs(3600);
    s.begin_earlier().await;
    let part = s.record(7290, 7250, "", "no playlist");
    s.prepare().await;
    s.prepare().await;
    s.assert_waiting().await;
    assert_eq!(starts(&part), 2, "no pause");

    s.give_up().await;
    s.round().await;
    assert!(s.durations().await.is_empty());
    assert!(part.exists());
    assert_eq!(s.audited().await, [("replay.fail".into(), None)]);
}

#[sqlx::test]
async fn gives_up_after_an_hour_without_files(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.round().await;
    assert_eq!(s.durations().await, [None]);
    s.age_everything(1).await;
    s.round().await;
    assert!(s.durations().await.is_empty());
    assert_eq!(s.audited().await, [("replay.fail".into(), None)]);
}

#[sqlx::test]
async fn deletes_after_the_retention_period(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "show");
    let unused = s.record(200, 31 * 86400, "", "never used");
    s.round().await;
    assert!(!unused.exists());
    s.age_everything(29).await;
    s.round().await;
    assert!(s.ready("index.m3u8").exists());

    s.age_everything(2).await;
    s.round().await;
    assert!(!s.ready("").exists());
    assert!(s.durations().await.is_empty());
    let entries = [("replay.ready", json!({ "duration_ms": 2500 })), ("replay.delete", json!({ "reason": "expired" }))];
    assert_eq!(s.audited().await, entries.map(|(action, detail)| (action.into(), Some(detail))));
}

#[sqlx::test]
async fn deletes_reports_after_180_days(pool: PgPool) {
    let s = Setup::new(pool).await;
    for days in [179, 181] {
        let sql = "INSERT INTO reports (kind, chat_id, room, reporter, reason, created_at)
             VALUES ('room', $1, 'room', 'vic', $2::text, now() - make_interval(days => $2))";
        sqlx::query(sql).bind(s.room).bind(days).execute(&s.recorder.store.pool).await.unwrap();
    }
    assert!(s.clean().await);
    assert_eq!(s.count("SELECT count(*) FROM reports").await, 1);
    assert_eq!(s.count("SELECT count(*) FROM reports WHERE reason = '179'").await, 1);
}

#[sqlx::test]
async fn deleting_a_room_deletes_its_files(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "show");
    s.round().await;
    let unused = s.record(500, 400, "", "unused");
    assert_eq!(s.recorder.store.delete_room(s.room, None).await.unwrap(), Changed::Yes);
    s.round().await;
    assert!(!s.ready("").exists() && !unused.exists());
    assert_eq!(s.audited().await[1], ("replay.delete".into(), Some(json!({ "reason": "room_deleted" }))));
}

#[sqlx::test]
async fn stops_ffmpeg_after_the_time_limit(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.recorder.time_limit = Duration::from_secs(1);
    s.begin_earlier().await;
    let slow = s.record(7290, 7250, "", "slow");
    s.record(7200, 7150, "", "good");
    s.prepare().await;
    s.assert_waiting().await;
    let process = slow_process(&slow).await;
    until(|| !process.exists()).await;

    s.give_up().await;
    s.prepare().await;
    assert_eq!(s.durations().await, [Some(2500)], "like a broken part");
    assert!(slow.exists());
    assert_eq!(s.published(), ["1-00000.ts", "index.m3u8"]);
    assert_eq!(s.audited().await[0].1, Some(json!({ "duration_ms": 2500, "missing_parts": 1 })));
}

#[sqlx::test]
async fn cleans_up_during_a_conversion(pool: PgPool) {
    let s = Setup::new(pool).await;
    let slow = s.record(90, 1, "", "slow");
    let expired = s.add_expired().await;
    fs::create_dir(&expired).unwrap();
    let stop = CancellationToken::new();
    let run = s.run(&stop);
    let process = slow_process(&slow).await;
    until(|| !expired.exists()).await;
    assert!(process.exists(), "still converting");
    stop.cancel();
    run.await.unwrap();
}

#[sqlx::test]
async fn stopping_cuts_off_a_conversion(pool: PgPool) {
    let s = Setup::new(pool).await;
    let raw = s.record(90, 1, "", "slow");
    let stop = CancellationToken::new();
    let run = s.run(&stop);
    let process = slow_process(&raw).await;
    stop.cancel();
    timeout(Duration::from_secs(5), run).await.unwrap().unwrap();
    until(|| !process.exists()).await;
    assert_eq!(s.count("SELECT count(*) FROM recordings").await, 0);
    assert!(raw.exists() && !s.ready("").exists());

    fs::write(&raw, "good").unwrap();
    s.recorder.prepare_replays(&stop).await.unwrap();
    assert_eq!(s.durations().await, [None], "nothing begins after the stop");
    s.prepare().await;
    assert_eq!(s.durations().await, [Some(2500)]);
}

#[sqlx::test]
async fn stopping_ends_the_cleanup(pool: PgPool) {
    let s = Setup::new(pool).await;
    let expired = s.add_expired().await;
    fs::create_dir(&expired).unwrap();
    let stop = CancellationToken::new();
    stop.cancel();
    assert!(!s.recorder.clean(&stop).await);
    assert!(expired.exists());
}

#[sqlx::test]
async fn cleans_up_beside_a_recording_that_cannot_be_deleted(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "show");
    s.prepare().await;
    let blocked = s.add_expired().await;
    fs::write(&blocked, "").unwrap();
    let other = s.add_expired().await;
    fs::create_dir(&other).unwrap();
    let raw = s.record(200, 31 * 86400, "", "never used");
    sqlx::query("INSERT INTO messages (chat_id, text, created_at) VALUES ($1, 'old', now() - interval '31 days')")
        .bind(s.room)
        .execute(&s.recorder.store.pool)
        .await
        .unwrap();
    s.execute("INSERT INTO audit_log (action, created_at) VALUES ('old', now() - interval '181 days')").await;

    assert!(!s.clean().await);
    assert!(!other.exists() && !raw.exists());
    assert_eq!(s.count("SELECT count(*) FROM messages WHERE text = 'old'").await, 0);
    assert_eq!(s.count("SELECT count(*) FROM audit_log WHERE action = 'old'").await, 0);
    assert_eq!(s.count("SELECT count(*) FROM recordings WHERE deleted_at IS NOT NULL").await, 1);

    fs::remove_file(blocked).unwrap();
    assert!(s.clean().await);
    assert_eq!(s.count("SELECT count(*) FROM recordings WHERE deleted_at IS NOT NULL").await, 2);
}

#[sqlx::test]
async fn cleans_up_beside_raw_files_that_cannot_be_deleted(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "show");
    s.prepare().await;
    let raw = s.dir.path().join("raw");
    let blocked = raw.join(format!("{}/1.flv", s.room));
    fs::create_dir(&blocked).unwrap();
    set_age(&blocked, 31 * 86400);
    let no_room = raw.join(Uuid::new_v4().to_string());
    fs::write(&no_room, "").unwrap();
    std::os::unix::fs::symlink("gone", raw.join(format!("{}/2.flv", s.room))).unwrap();
    // Directories have no order, so there are several on both sides
    let mut old = Vec::new();
    for started in 200..205 {
        old.push(s.record(started, 31 * 86400, "", "never used"));
        let other = raw.join(Uuid::new_v4().to_string());
        fs::create_dir(&other).unwrap();
        old.push(other.join("1.flv"));
        fs::write(other.join("1.flv"), "").unwrap();
        set_age(&other.join("1.flv"), 31 * 86400);
    }

    assert!(!s.clean().await);
    assert!(old.iter().all(|file| !file.exists()));
    assert!(blocked.exists());

    fs::remove_dir(blocked).unwrap();
    assert!(!s.clean().await);
    fs::remove_file(no_room).unwrap();
    assert!(s.clean().await, "a file that is gone is no failure");
}

#[sqlx::test]
async fn keeps_raw_files_that_a_broadcast_needs(pool: PgPool) {
    let s = Setup::new(pool).await;
    let raw = s.record(90, 31 * 86400, "", "broken");
    assert!(s.clean().await);
    assert!(raw.exists(), "not prepared yet");

    s.age_everything(1).await;
    s.prepare().await;
    s.execute("UPDATE broadcasts SET status = 'interrupted'").await;
    assert!(s.clean().await);
    assert!(raw.exists(), "not ended");

    s.execute("UPDATE broadcasts SET status = 'ended'").await;
    assert!(s.clean().await);
    assert!(!raw.exists());
}

#[sqlx::test]
async fn deleting_a_room_ends_its_conversion(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.execute(
        "UPDATE broadcasts SET created_at = created_at - interval '2 h', live_at = live_at - interval '2 h',
             ended_at = ended_at - interval '2 h'",
    )
    .await;
    // Comes next, and has waited long enough to be given up
    s.add_broadcast(1).await;
    s.execute("UPDATE broadcasts SET ended_at = ended_at - interval '1 min' WHERE created_at = ended_at").await;
    s.record(7290, 7250, "", "good");
    s.record(7240, 7201, "", "broken until deleted");
    s.delete_room_during_conversion(1).await;
    assert_eq!(s.count("SELECT count(*) FROM recordings").await, 0);
    assert_eq!(s.audited().await, []);
}

#[sqlx::test]
async fn deleting_a_room_deletes_a_replay_that_was_being_prepared(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "good until deleted");
    s.delete_room_during_conversion(0).await;
    let actions: Vec<String> = s.audited().await.into_iter().map(|(action, _)| action).collect();
    assert_eq!(actions, ["replay.ready", "replay.delete"]);
}

#[sqlx::test]
async fn removes_what_attempts_left_for_a_deleted_room(pool: PgPool) {
    let s = Setup::new(pool).await;
    let ready = s.ready("");
    let work = ready.with_extension("tmp");
    fs::create_dir_all(&ready).unwrap();
    fs::create_dir(&work).unwrap();
    assert_eq!(s.recorder.store.delete_room(s.room, None).await.unwrap(), Changed::Yes);
    assert!(s.clean().await);
    assert!(ready.exists() && work.exists(), "an attempt may be running");
    s.prepare().await;
    assert!(!ready.exists() && !work.exists());
}

#[sqlx::test]
async fn repeats_what_could_not_be_audited(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.recorder.retry_after = Duration::from_secs(3600);
    let raw = s.record(90, 1, "", "show");
    s.refuse_audit_entries().await;
    s.prepare().await;
    assert_eq!(s.count("SELECT count(*) FROM recordings").await, 0);
    assert!(raw.exists() && s.ready("index.m3u8").exists());
    s.accept_audit_entries().await;
    s.prepare().await;
    assert_eq!(starts(&raw), 1, "pause");
    s.recorder.retry_after = Duration::ZERO;
    s.prepare().await;
    assert_eq!(s.durations().await, [Some(2500)]);
    assert!(!raw.exists() && s.ready("index.m3u8").exists());

    s.age_everything(31).await;
    s.refuse_audit_entries().await;
    assert!(!s.clean().await);
    assert_eq!(s.count("SELECT count(*) FROM recordings WHERE deleted_at IS NULL").await, 1);
    assert!(!s.ready("").exists());
    s.accept_audit_entries().await;
    assert!(s.clean().await);
    assert!(s.durations().await.is_empty());
    let actions: Vec<String> = s.audited().await.into_iter().map(|(action, _)| action).collect();
    assert_eq!(actions, ["replay.ready", "replay.delete"]);
}

#[sqlx::test]
async fn an_attempt_starts_without_the_files_of_an_earlier_one(pool: PgPool) {
    let s = Setup::new(pool).await;
    fs::create_dir_all(s.ready("")).unwrap();
    fs::write(s.ready("index.m3u8"), "earlier").unwrap();
    s.record(90, 1, "", "broken");
    s.prepare().await;
    assert!(!s.ready("").exists());
}

#[sqlx::test]
async fn only_complete_cleanups_are_measured(pool: PgPool) {
    let s = Setup::new(pool).await;
    let measured = &s.recorder.store.background.cleaned;
    measured.set(1);
    let blocked = s.add_expired().await;
    fs::write(&blocked, "").unwrap();
    assert!(!s.clean().await);
    s.prepare().await;
    assert_eq!(measured.get(), 1);

    fs::remove_file(blocked).unwrap();
    let before = unix_now();
    assert!(s.clean().await);
    assert!(measured.get() >= before);
}

#[sqlx::test]
async fn cleanups_are_measured_during_a_conversion(pool: PgPool) {
    let s = Setup::new(pool).await;
    let slow = s.record(90, 1, "", "slow");
    let measured = &s.recorder.store.background.cleaned;
    measured.set(1);
    let stop = CancellationToken::new();
    let run = s.run(&stop);
    let process = slow_process(&slow).await;
    until(|| measured.get() > 1).await;
    assert!(process.exists(), "still converting");
    assert_eq!(s.measured("livec_replays_waiting"), Some(1));
    stop.cancel();
    run.await.unwrap();
    assert_eq!(s.failures(), Some(0), "cut off by the stop");
}

#[sqlx::test]
async fn failed_conversions_are_counted(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    let part = s.record(90, 1, "", "broken");
    s.prepare().await;
    assert_eq!(s.failures(), Some(1), "exit status");
    fs::write(&part, "cut playlist").unwrap();
    s.prepare().await;
    assert_eq!(s.failures(), Some(2), "output");

    s.recorder.ffmpeg = "/missing/ffmpeg".into();
    s.prepare().await;
    assert_eq!(s.failures(), Some(3), "start");

    s.recorder.ffmpeg = FAKE_FFMPEG.into();
    s.recorder.time_limit = Duration::from_millis(200);
    fs::write(&part, "slow").unwrap();
    s.prepare().await;
    assert_eq!(s.failures(), Some(4), "time limit");
}

#[sqlx::test]
async fn conversions_without_a_failure_are_not_counted(pool: PgPool) {
    let s = Setup::new(pool).await;
    let part = s.record(90, 1, "", "");
    for content in ["no segments", "no playlist", "no frames"] {
        fs::write(&part, content).unwrap();
        s.prepare().await;
    }
    assert_eq!(starts(&part), 3);

    fs::write(&part, "broken until deleted").unwrap();
    let segment = s.dir.path().join(format!("ready/{}.tmp/0-00000.ts", s.broadcast));
    let delete = async {
        until(|| segment.exists()).await;
        fs::remove_file(&part).unwrap();
    };
    tokio::join!(s.prepare(), delete);
    assert_eq!(s.failures(), Some(0));
}

#[sqlx::test]
async fn waiting_replays_are_counted(pool: PgPool) {
    let s = Setup::new(pool).await;
    let waiting = || s.measured("livec_replays_waiting");
    s.execute("ALTER TABLE broadcasts RENAME COLUMN live_at TO hidden").await;
    s.recorder.store.background.cleaned.set(1);
    assert!(!s.clean().await);
    assert_eq!(s.recorder.store.background.cleaned.get(), 1);
    assert_eq!(waiting(), None, "never counted");

    s.execute("ALTER TABLE broadcasts RENAME COLUMN hidden TO live_at").await;
    assert!(s.clean().await);
    assert_eq!(waiting(), Some(1));
    s.record(90, 1, "", "show");
    s.round().await;
    assert_eq!(waiting(), Some(0));
}

#[sqlx::test]
async fn free_space_is_measured(pool: PgPool) {
    let s = Setup::new(pool).await;
    let free = || s.measured("livec_recordings_free_bytes");
    assert!(s.clean().await);
    assert!(free().is_some_and(|bytes| bytes > 0));

    s.recorder.store.background.cleaned.set(1);
    fs::remove_dir_all(s.dir.path()).unwrap();
    s.execute("INSERT INTO audit_log (action, created_at) VALUES ('old', now() - interval '181 days')").await;
    assert!(!s.clean().await);
    assert_eq!(free(), None);
    assert_eq!(s.recorder.store.background.cleaned.get(), 1);
    assert_eq!(s.count("SELECT count(*) FROM audit_log WHERE action = 'old'").await, 0, "the round goes on");
}

#[sqlx::test]
async fn cuts_a_clip_at_the_keyframes_around_its_range(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.add_replay(&[&["a", "b"], &["c", "d"]]).await;
    let one = s.add_clip(8000, 11_500).await;
    let two = s.add_clip(9000, 14_500).await;
    assert_eq!(s.clips().await, [(None, false), (None, false)]);
    s.export(&s.exporter()).await;
    assert_eq!(s.clips().await, [(Some(4000), false), (Some(8000), false)]);

    assert_eq!(s.list(&format!("clips/{one}")), ["0-00001.ts", "0-00002.ts", "index.m3u8"]);
    let files = ["0-00001.ts", "0-00002.ts", "1-00000.ts", "1-00001.ts"];
    assert_eq!(s.list(&format!("clips/{two}")), [&files[..], &["index.m3u8"]].concat());
    let directory = s.dir.path().join(format!("clips/{two}"));
    let texts = files.map(|file| fs::read_to_string(directory.join(file)).unwrap().trim_end().to_owned());
    assert_eq!(texts, ["b", "b", "c", "c"]);
    let playlist = fs::read_to_string(directory.join("index.m3u8")).unwrap();
    assert!(playlist.contains("0-00002.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:2.000000,\n1-00000.ts"), "{playlist}");
    assert!(playlist.ends_with("1-00001.ts\n#EXT-X-ENDLIST\n"));
}

#[sqlx::test]
async fn a_restart_repeats_a_clip_that_was_cut_off(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.add_replay(&[&["slow", "b"]]).await;
    let first = s.add_clip(0, 5000).await;
    let second = s.add_clip(6000, 9000).await;
    let work = s.dir.path().join(format!("clips/{first}.tmp"));
    let (stop, exporter) = (CancellationToken::new(), s.exporter());
    let cancel = async {
        let process = slow_process(&work.join("source.m3u8")).await;
        assert_eq!(s.list("clips"), [format!("{first}.tmp")], "one after the other");
        stop.cancel();
        process
    };
    let ((), process) = tokio::join!(exporter.run(&s.recorder.store, &stop), cancel);
    until(|| !process.exists()).await;
    assert_eq!(s.clips().await, [(None, false), (None, false)]);
    assert!(s.list("clips").is_empty());

    // A killed service leaves its work, and maybe a clip whose result was not stored
    fs::write(s.ready("0-00000.ts"), format!("{:<188}", "a")).unwrap();
    for left in [work, s.dir.path().join(format!("clips/{first}")), s.dir.path().join("downloads/x.tmp")] {
        fs::create_dir_all(&left).unwrap();
        fs::write(left.join("9-00000.ts"), "left").unwrap();
    }
    let (stop, exporter) = (CancellationToken::new(), s.exporter());
    let cancel = async {
        while s.clips().await != [(Some(6000), false), (Some(4000), false)] {
            sleep(Duration::from_millis(5)).await;
        }
        stop.cancel();
    };
    timeout(Duration::from_secs(5), async { tokio::join!(exporter.run(&s.recorder.store, &stop), cancel) }).await.unwrap();
    let mut expected = [first.to_string(), second.to_string()];
    expected.sort();
    assert_eq!(s.list("clips"), expected);
    assert!(!s.list(&format!("clips/{first}")).contains(&"9-00000.ts".into()) && s.list("downloads").is_empty());
}

#[sqlx::test]
async fn a_slow_replay_does_not_delay_clips(pool: PgPool) {
    let s = Setup::new(pool).await;
    let replay = s.add_replay(&[&["a"]]).await;
    s.add_broadcast(1).await;
    s.execute("UPDATE broadcasts SET created_at = created_at - interval '1 min' WHERE created_at = ended_at").await;
    let slow = s.record(3620, 3600, "", "slow");
    let stop = CancellationToken::new();
    let run = s.run(&stop);
    let process = slow_process(&slow).await;
    s.add_clip(0, 2000).await;
    let exporter = s.exporter();
    exporter.request_file(replay).await.unwrap();
    s.export(&exporter).await;
    assert_eq!(s.clips().await, [(Some(2000), false)]);
    assert!(matches!(exporter.file_state(replay).await.unwrap(), FileState::Ready(_)));
    assert!(process.exists(), "still converting");
    stop.cancel();
    run.await.unwrap();
}

#[sqlx::test]
async fn a_failed_clip_leaves_nothing(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.add_replay(&[&["", "good"]]).await;
    for cut in ["broken", "no segments", "empty playlist", "cut playlist", "empty segment", "cut segment", "missing segment"] {
        fs::write(s.ready("0-00000.ts"), format!("{cut:<188}")).unwrap();
        s.add_clip(0, 5000).await;
        s.export(&s.exporter()).await;
        assert_eq!(s.clips().await.last(), Some(&(None, true)), "{cut}");
        assert!(s.list("clips").is_empty(), "{cut}");
    }
    let failed = s.clips().await.len();
    s.add_clip(6000, 9000).await;
    s.export(&s.exporter_with(u64::MAX / 2)).await;
    assert!(s.clips().await.iter().all(|clip| *clip == (None, true)), "no space");
    assert!(s.list("clips").is_empty());

    s.recorder.time_limit = Duration::from_millis(300);
    fs::write(s.ready("0-00000.ts"), format!("{:<188}", "slow")).unwrap();
    s.add_clip(0, 5000).await;
    s.export(&s.exporter()).await;
    assert_eq!(s.clips().await.iter().filter(|clip| clip.1).count(), failed + 2, "time limit");
    s.add_clip(6000, 9000).await;
    s.export(&s.exporter()).await;
    assert_eq!(s.clips().await.last(), Some(&(Some(4000), false)), "others go on");
    assert_eq!(s.failures(), Some(0), "only recorded files count");
}

#[sqlx::test]
async fn makes_an_mp4_file_on_request(pool: PgPool) {
    let s = Setup::new(pool).await;
    let replay = s.add_replay(&[&["a", "b"], &["c"]]).await;
    let clip = Media::Clip(s.add_clip(0, 4000).await);
    let exporter = s.exporter();
    s.export(&exporter).await;
    for media in [replay, clip] {
        assert_eq!(exporter.file_state(media).await.unwrap(), FileState::None);
        for _ in 0..2 {
            assert_eq!(exporter.request_file(media).await.unwrap(), FileState::Preparing);
        }
    }
    s.export(&exporter).await;
    assert_eq!(s.list("downloads").len(), 2);
    let path = s.dir.path().join(format!("downloads/{}.mp4", s.broadcast));
    let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
    let order: Vec<_> = ["moov", "mdat", "a  ", "b  ", "c  "].iter().map(|part| text.find(part).unwrap()).collect();
    assert!(order.is_sorted(), "{text}");

    // Finished files stay after a restart
    let ready = FileState::Ready(fs::metadata(&path).unwrap().len());
    let exporter = s.exporter();
    assert_eq!(exporter.file_state(replay).await.unwrap(), ready);
    assert_eq!(exporter.request_file(replay).await.unwrap(), ready);
    assert!(!exporter.round(&s.recorder.store, &CancellationToken::new()).await.unwrap(), "nothing to do");
}

#[sqlx::test]
async fn a_failed_mp4_file_leaves_nothing(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    let replay = s.add_replay(&[&["", "good"]]).await;
    let failed = FileState::Failed("conversion_failed");
    let exporter = s.exporter();
    for cut in ["broken", "no index", "late index", "cut file", "short file", "no file"] {
        fs::write(s.ready("0-00000.ts"), format!("{cut:<188}")).unwrap();
        assert_eq!(exporter.request_file(replay).await.unwrap(), FileState::Preparing);
        s.export(&exporter).await;
        assert_eq!(exporter.file_state(replay).await.unwrap(), failed, "{cut}");
        assert!(s.list("downloads").is_empty(), "{cut}");
    }
    assert!(s.exporter_with(u64::MAX / 2).request_file(replay).await.is_err_and(|error| error.to_string() == "disk_full"));

    s.recorder.time_limit = Duration::from_millis(300);
    fs::write(s.ready("0-00000.ts"), format!("{:<188}", "slow")).unwrap();
    let exporter = s.exporter();
    exporter.request_file(replay).await.unwrap();
    s.export(&exporter).await;
    assert_eq!(exporter.file_state(replay).await.unwrap(), failed, "time limit");
    assert!(s.list("downloads").is_empty());

    fs::write(s.ready("0-00000.ts"), format!("{:<188}", "a")).unwrap();
    exporter.request_file(replay).await.unwrap();
    s.export(&exporter).await;
    assert!(matches!(exporter.file_state(replay).await.unwrap(), FileState::Ready(_)), "asked again");
}

/// A segment with pictures and, given the start of an ADTS header, sound.
fn segment(sound: Option<[u8; 4]>) -> Vec<u8> {
    let start = [0x47, 0x50, 0, 0x10, 0, 2, 0xb0, 0x17, 0, 1, 0xc1, 0, 0, 0xe1, 0, 0xf0, 0, 0x1b, 0xe1, 0, 0xf0, 0];
    let mut segment = start.to_vec();
    if let Some(header) = sound {
        segment.extend([0x0f, 0xe1, 1, 0xf0, 0]);
        segment.resize(188, 0xff);
        segment.extend([0x47, 0x41, 1, 0x10, 0, 0, 1, 0xc0, 0, 0, 0x80, 0x80, 5, 0x21, 0, 7, 0xd8, 0x61]);
        segment.extend(header);
    } else {
        segment[7] = 0x12;
    }
    segment.resize(segment.len().next_multiple_of(188), 0xff);
    segment
}

#[sqlx::test]
async fn an_mp4_file_has_only_one_kind_of_sound(pool: PgPool) {
    let s = Setup::new(pool).await;
    let replay = s.add_replay(&[&["a"], &["b"], &["c"]]).await;
    let (stereo_48, stereo_44, mono_48) =
        (Some([0xff, 0xf1, 0x4c, 0x80]), Some([0xff, 0xf1, 0x50, 0x80]), Some([0xff, 0xf1, 0x4c, 0x40]));
    let write = |sounds: [Option<[u8; 4]>; 3]| {
        for (index, sound) in sounds.into_iter().enumerate() {
            fs::write(s.ready(&format!("{index}-00000.ts")), segment(sound)).unwrap();
        }
    };
    let exporter = s.exporter();
    for sounds in [[stereo_48, stereo_44, stereo_48], [None, stereo_48, mono_48], [stereo_48, None, stereo_44]] {
        write(sounds);
        exporter.request_file(replay).await.unwrap();
        s.export(&exporter).await;
        assert_eq!(exporter.file_state(replay).await.unwrap(), FileState::Failed("mixed_sound"), "{sounds:x?}");
        assert!(s.list("downloads").is_empty());
    }
    let inside = Media::Clip(s.add_clip(0, 6000).await);
    let across = Media::Clip(s.add_clip(4000, 14_000).await);
    s.export(&exporter).await;
    for media in [inside, across] {
        exporter.request_file(media).await.unwrap();
    }
    s.export(&exporter).await;
    assert!(matches!(exporter.file_state(inside).await.unwrap(), FileState::Ready(_)));
    assert_eq!(exporter.file_state(across).await.unwrap(), FileState::Failed("mixed_sound"));

    for sounds in [[None, stereo_44, stereo_44], [None; 3]] {
        write(sounds);
        exporter.request_file(replay).await.unwrap();
        s.export(&exporter).await;
        assert!(matches!(exporter.file_state(replay).await.unwrap(), FileState::Ready(_)), "{sounds:x?}");
        fs::remove_file(s.dir.path().join(format!("downloads/{}.mp4", s.broadcast))).unwrap();
    }
}

#[sqlx::test]
async fn stopping_cuts_off_an_mp4_file(pool: PgPool) {
    let s = Setup::new(pool).await;
    let replay = s.add_replay(&[&["slow"]]).await;
    let (stop, exporter) = (CancellationToken::new(), s.exporter());
    exporter.request_file(replay).await.unwrap();
    let list = s.dir.path().join(format!("downloads/{}.tmp/v.txt", s.broadcast));
    let cancel = async {
        let process = slow_process(&list).await;
        stop.cancel();
        process
    };
    let ((), process) = tokio::join!(exporter.run(&s.recorder.store, &stop), cancel);
    until(|| !process.exists()).await;
    assert!(s.list("downloads").is_empty());
    assert_eq!(s.exporter().file_state(replay).await.unwrap(), FileState::None, "forgotten after a restart");
}

#[sqlx::test]
async fn only_some_mp4_files_wait(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.add_replay(&[&["a"]]).await;
    let mut clips = vec![];
    for _ in 0..11 {
        clips.push(Media::Clip(s.add_clip(0, 2000).await));
        s.export(&s.exporter()).await;
    }
    let exporter = s.exporter();
    for clip in &clips[..10] {
        assert_eq!(exporter.request_file(*clip).await.unwrap(), FileState::Preparing);
    }
    assert!(exporter.request_file(clips[10]).await.is_err_and(|error| error.to_string() == "files_waiting"));
    assert_eq!(exporter.request_file(clips[0]).await.unwrap(), FileState::Preparing, "waits already");
    s.export(&exporter).await;
    assert_eq!(exporter.request_file(clips[10]).await.unwrap(), FileState::Preparing);
}

impl Setup {
    /// Makes a clip, and an MP4 file of it and of the replay. Gives the names in `clips` and `downloads`.
    async fn add_exports(&self) -> (Uuid, Vec<String>) {
        let replay = self.add_replay(&[&["a", "b"]]).await;
        let clip = self.add_clip(0, 4000).await;
        let exporter = self.exporter();
        self.export(&exporter).await;
        for media in [replay, Media::Clip(clip)] {
            exporter.request_file(media).await.unwrap();
        }
        self.export(&exporter).await;
        assert_eq!((self.list("clips").len(), self.list("downloads").len()), (1, 2));
        (clip, self.list("downloads"))
    }
}

#[sqlx::test]
async fn a_deleted_clip_takes_its_files_along(pool: PgPool) {
    let s = Setup::new(pool).await;
    let (clip, _) = s.add_exports().await;
    assert!(s.clean().await);
    assert_eq!((s.list("clips").len(), s.list("downloads").len()), (1, 2));
    assert!(s.recorder.store.delete_clip(s.room, clip, None).await.unwrap());
    assert!(s.clips().await.is_empty());
    assert!(s.clean().await);
    assert!(s.list("clips").is_empty());
    assert_eq!(s.list("downloads"), [format!("{}.mp4", s.broadcast)]);
    assert!(s.ready("index.m3u8").exists());
}

#[sqlx::test]
async fn clips_and_mp4_files_end_with_their_replay(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.add_exports().await;
    s.add_clip(0, 4000).await;
    s.age_everything(31).await;
    assert!(s.clean().await);
    assert!(s.list("clips").is_empty() && s.list("downloads").is_empty() && s.list("ready").is_empty());
    assert_eq!(s.count("SELECT count(*) FROM clips").await, 0);
}

#[sqlx::test]
async fn clips_and_mp4_files_end_with_their_room(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.add_exports().await;
    s.add_clip(0, 4000).await;
    assert_eq!(s.recorder.store.delete_room(s.room, None).await.unwrap(), Changed::Yes);
    assert!(s.recorder.store.waiting_clip().await.unwrap().is_none());
    assert!(s.clean().await);
    assert!(s.list("clips").is_empty() && s.list("downloads").is_empty() && s.list("ready").is_empty());
    assert_eq!(s.count("SELECT count(*) FROM clips").await, 0);
}

#[sqlx::test]
async fn a_clip_that_is_deleted_while_it_is_made_leaves_nothing(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.add_replay(&[&["wait"]]).await;
    let clip = s.add_clip(0, 4000).await;
    let source = s.dir.path().join(format!("clips/{clip}.tmp/source.m3u8"));
    let delete = async {
        until(|| starts(&source) > 0).await;
        assert!(s.recorder.store.delete_clip(s.room, clip, None).await.unwrap());
        assert!(s.clean().await);
        assert!(source.exists(), "unfinished work belongs to the exporter");
        fs::write(source.with_file_name("go"), "").unwrap();
    };
    let exporter = s.exporter();
    tokio::join!(s.export(&exporter), delete);
    assert!(s.clean().await);
    assert!(s.list("clips").is_empty());
}

#[sqlx::test]
async fn mp4_files_go_after_their_time(pool: PgPool) {
    let s = Setup::new(pool).await;
    let (clip, files) = s.add_exports().await;
    for file in &files {
        set_age(&s.dir.path().join("downloads").join(file), 6 * 3600 - 60);
    }
    assert!(s.clean().await);
    assert_eq!(s.list("downloads"), files);
    set_age(&s.dir.path().join(format!("downloads/{clip}.mp4")), 6 * 3600 + 1);
    // Files without a row, as after a crash
    let gone = Uuid::new_v4();
    fs::create_dir(s.dir.path().join(format!("clips/{gone}"))).unwrap();
    fs::write(s.dir.path().join(format!("downloads/{gone}.mp4")), "").unwrap();
    assert!(s.clean().await);
    assert_eq!(s.list("downloads"), [format!("{}.mp4", s.broadcast)]);
    assert_eq!(s.list("clips"), [clip.to_string()]);
}

#[sqlx::test]
async fn cleans_up_beside_a_clip_that_cannot_be_deleted(pool: PgPool) {
    let s = Setup::new(pool).await;
    for directory in ["clips", "downloads"] {
        fs::create_dir(s.dir.path().join(directory)).unwrap();
    }
    let blocked = [format!("clips/{}", Uuid::new_v4()), format!("downloads/{}.mp4", Uuid::new_v4())];
    fs::write(s.dir.path().join(&blocked[0]), "").unwrap();
    fs::create_dir(s.dir.path().join(&blocked[1])).unwrap();
    for _ in 0..5 {
        fs::create_dir(s.dir.path().join(format!("clips/{}", Uuid::new_v4()))).unwrap();
        fs::write(s.dir.path().join(format!("downloads/{}.mp4", Uuid::new_v4())), "").unwrap();
    }
    assert!(!s.clean().await);
    assert_eq!((s.list("clips").len(), s.list("downloads").len()), (1, 1));
}
