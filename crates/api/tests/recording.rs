#![allow(clippy::unwrap_used, reason = "tests stop at the first failure")]

use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use livec_api::{
    accounts::{Role, User},
    recorder::Recorder,
    store::{Changed, Mode, PublishCredential, Store},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tempfile::TempDir;
use uuid::Uuid;

/// Writes one segment of 2.5 s, or fails when the input contains "broken".
const FAKE_FFMPEG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-ffmpeg.sh");

/// The user as the one who does something.
fn by(id: Uuid) -> User {
    User { id, username: "owner".into(), role: Role::Streamer }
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
            recorder: Recorder { store, directory: dir.path().into(), ffmpeg: FAKE_FFMPEG.into(), keep_days: 30 },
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
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(changed))
            .unwrap();
        path
    }

    async fn durations(&self) -> Vec<Option<i64>> {
        self.recorder.store.recordings(self.room).await.unwrap().iter().map(|r| r.duration_ms).collect()
    }

    fn ready(&self, file: &str) -> PathBuf {
        self.dir.path().join(format!("ready/{}/{file}", self.broadcast))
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
    s.recorder.round().await.unwrap();

    assert_eq!(s.durations().await, [Some(5000)]);
    let playlist = fs::read_to_string(s.ready("index.m3u8")).unwrap();
    assert!(playlist.contains("0-00000.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:2.500000,\n1-00000.ts\n#EXT-X-ENDLIST"), "{playlist}");
    assert!(playlist.contains("#EXT-X-TARGETDURATION:3\n"));
    assert_eq!(fs::read_to_string(s.ready("0-00000.ts")).unwrap(), "first");
    assert!(!first.exists() && !second.exists());
    assert!(earlier.exists(), "files of other broadcasts stay");
}

#[sqlx::test]
async fn waits_for_open_files_and_uses_abandoned_ones(pool: PgPool) {
    let s = Setup::new(pool).await;
    let open = s.record(90, 1, ".tmp", "open");
    s.recorder.round().await.unwrap();
    assert_eq!(s.durations().await, [None], "still being prepared");

    fs::File::options().write(true).open(&open).unwrap().set_modified(SystemTime::now() - Duration::from_secs(61)).unwrap();
    s.recorder.round().await.unwrap();
    assert_eq!(s.durations().await, [Some(2500)]);
}

#[sqlx::test]
async fn skips_and_keeps_a_broken_part(pool: PgPool) {
    let s = Setup::new(pool).await;
    let broken = s.record(90, 50, "", "broken");
    s.record(40, 1, "", "good");
    s.recorder.round().await.unwrap();
    assert_eq!(s.durations().await, [Some(2500)]);
    assert!(broken.exists());
}

#[sqlx::test]
async fn gives_up_after_an_hour_without_files(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.recorder.round().await.unwrap();
    assert_eq!(s.durations().await, [None]);
    s.age_everything(1).await;
    s.recorder.round().await.unwrap();
    assert!(s.durations().await.is_empty());
    assert_eq!(s.audited().await, [("replay.fail".into(), None)]);
}

#[sqlx::test]
async fn deletes_after_the_retention_period(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "show");
    let unused = s.record(200, 31 * 86400, "", "never used");
    s.recorder.round().await.unwrap();
    assert!(!unused.exists());
    s.age_everything(29).await;
    s.recorder.round().await.unwrap();
    assert!(s.ready("index.m3u8").exists());

    s.age_everything(2).await;
    s.recorder.round().await.unwrap();
    assert!(!s.ready("").exists());
    assert!(s.durations().await.is_empty());
    let entries = [("replay.ready", json!({ "duration_ms": 2500 })), ("replay.delete", json!({ "reason": "expired" }))];
    assert_eq!(s.audited().await, entries.map(|(action, detail)| (action.into(), Some(detail))));
}

#[sqlx::test]
async fn deleting_a_room_deletes_its_files(pool: PgPool) {
    let s = Setup::new(pool).await;
    s.record(90, 1, "", "show");
    s.recorder.round().await.unwrap();
    let unused = s.record(500, 400, "", "unused");
    assert_eq!(s.recorder.store.delete_room(s.room, None).await.unwrap(), Changed::Yes);
    s.recorder.round().await.unwrap();
    assert!(!s.ready("").exists() && !unused.exists());
    assert_eq!(s.audited().await[1], ("replay.delete".into(), Some(json!({ "reason": "room_deleted" }))));
}
