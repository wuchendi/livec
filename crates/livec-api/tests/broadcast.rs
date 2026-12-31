#![allow(clippy::unwrap_used, reason = "tests stop at the first failure")]

#[path = "broadcast/access.rs"]
mod access;
#[path = "broadcast/announcements.rs"]
mod announcements;
#[path = "broadcast/clips.rs"]
mod clips;
#[path = "broadcast/covers.rs"]
mod covers;
#[path = "broadcast/figures.rs"]
mod figures;
#[path = "broadcast/meeting_chats.rs"]
mod meeting_chats;
#[path = "broadcast/meeting_guests.rs"]
mod meeting_guests;
#[path = "broadcast/meetings.rs"]
mod meetings;
#[path = "broadcast/moderation.rs"]
mod moderation;
#[path = "broadcast/transcodes.rs"]
mod transcodes;

use std::{
    collections::HashMap,
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::Path,
    http::{HeaderMap, Request, StatusCode, request::Builder},
    response::Redirect,
    routing::post,
};
use futures_util::{FutureExt, StreamExt};
use livec_api::{
    app::{App, Config},
    http::{internal_router, public_router},
    kit::{
        credential::{hash, unix_ms, unix_now},
        stream::Stream,
    },
    modules::{
        account::{Role, User},
        broadcast::{EndReason, PublishCredential, Status},
        cover::Taking,
        figure,
        notification::{self, Alertmanager},
        playback::Transcoding,
        recording::{ExpiredRecording, Exporting, NewClip, Range},
        room::{Access, Changed, Mode, RoomEdit},
        stage::Accepted,
    },
    reconciler::Reconciler,
    servers::{
        livekit::{LiveKit, Person, Stage, StageError, StageState},
        srs::{Delivery, LiveStream, MediaError, Player, Segment, Transcoded},
    },
    store::Store,
};
use livekit_api::access_token::TokenVerifier;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use tower::ServiceExt;
use uuid::Uuid;

const KEY: PublishCredential = PublishCredential::StreamKey("key");

/// The media server gives this name for addresses without another one.
const VHOST: &str = "__defaultVhost__";

/// `None` stands for an unreachable media server.
#[derive(Clone, Default)]
struct FakeMedia {
    streams: Arc<Mutex<Option<HashMap<String, LiveStream>>>>,
    players: Arc<Mutex<Option<Vec<Player>>>>,
    transcodes: Arc<Mutex<HashMap<String, Transcoded>>>,
    disconnected: Arc<Mutex<Vec<String>>>,
}

impl FakeMedia {
    fn show(&self, streams: &[(Uuid, &str, bool)]) {
        let map = streams.iter().map(|(room, client, has_picture)| {
            (room.to_string(), LiveStream { client_id: (*client).into(), short_side: has_picture.then_some(1080) })
        });
        *self.streams.lock().unwrap() = Some(map.collect());
    }

    fn fail(&self) {
        *self.streams.lock().unwrap() = None;
    }
}

impl Delivery for FakeMedia {
    async fn live_streams(&self) -> Result<HashMap<String, LiveStream>, MediaError> {
        self.streams.lock().unwrap().clone().ok_or_else(|| MediaError::Answer("down".into()))
    }

    async fn transcodes(&self) -> Result<HashMap<String, Transcoded>, MediaError> {
        Ok(self.transcodes.lock().unwrap().clone())
    }

    async fn players(&self) -> Result<Vec<Player>, MediaError> {
        self.players.lock().unwrap().clone().ok_or_else(|| MediaError::Answer("down".into()))
    }

    async fn last_segment(&self, room: Uuid) -> Result<Option<Segment>, MediaError> {
        let has_stream = self.live_streams().await?.contains_key(&room.to_string());
        Ok(has_stream.then(|| Segment { url: room.to_string(), duration: Duration::from_secs(2) }))
    }

    async fn disconnect(&self, client_id: &str) -> Result<(), MediaError> {
        self.disconnected.lock().unwrap().push(client_id.into());
        Ok(())
    }
}

/// `None` stands for an unreachable stage server.
#[derive(Clone, Default)]
struct FakeStage {
    stages: Arc<Mutex<Option<HashMap<String, StageState>>>>,
    composites: Arc<Mutex<Vec<String>>>,
    stopped: Arc<Mutex<Vec<String>>>,
    removed: Arc<Mutex<Vec<String>>>,
    closed: Arc<Mutex<Vec<String>>>,
    /// Changed rights to share a screen: room, person and whether they may.
    allowed: Arc<Mutex<Vec<(String, String, bool)>>>,
}

impl FakeStage {
    fn show(&self, stage: Uuid, people: &[&str], has_composite: bool) {
        let people = people.iter().map(|p| Person { identity: (*p).into(), is_publishing: true, ..Person::default() }).collect();
        let composites = if has_composite { vec!["e1".into()] } else { vec![] };
        *self.stages.lock().unwrap() = Some(HashMap::from([(stage.to_string(), StageState { people, composites })]));
    }

    fn fail(&self) {
        *self.stages.lock().unwrap() = None;
    }
}

impl Stage for FakeStage {
    async fn rooms(&self) -> Result<HashMap<String, Vec<Person>>, StageError> {
        let stages = self.stages.lock().unwrap().clone().ok_or(StageError::Unavailable)?;
        Ok(stages.into_iter().map(|(name, stage)| (name, stage.people)).collect())
    }

    async fn composites(&self) -> Result<Vec<(String, String)>, StageError> {
        let stages = self.stages.lock().unwrap().clone().ok_or(StageError::Unavailable)?;
        Ok(stages.into_iter().flat_map(|(name, stage)| stage.composites.into_iter().map(move |id| (name.clone(), id))).collect())
    }

    async fn start_composite(&self, _: Uuid, rtmp_url: String) -> Result<(), StageError> {
        self.composites.lock().unwrap().push(rtmp_url);
        Ok(())
    }

    async fn stop_composite(&self, id: &str) -> Result<(), StageError> {
        self.stopped.lock().unwrap().push(id.into());
        Ok(())
    }

    async fn remove(&self, _: &str, identity: &str) -> Result<(), StageError> {
        self.removed.lock().unwrap().push(identity.into());
        Ok(())
    }

    async fn allow_screen(&self, room: &str, identity: &str, is_allowed: bool) -> Result<(), StageError> {
        self.allowed.lock().unwrap().push((room.into(), identity.into(), is_allowed));
        Ok(())
    }

    async fn close(&self, stage: &str) -> Result<(), StageError> {
        self.closed.lock().unwrap().push(stage.into());
        Ok(())
    }
}

/// The user as the one who does something.
fn by(id: Uuid) -> User {
    User { id, username: "owner".into(), role: Role::Streamer }
}

struct Setup {
    store: Store,
    media: FakeMedia,
    stage: FakeStage,
    reconciler: Reconciler<FakeMedia, FakeStage>,
    owner: Uuid,
    room: Uuid,
    broadcast: Uuid,
}

impl Setup {
    async fn new(pool: PgPool) -> Self {
        Self::with_mode(pool, Mode::Standard).await
    }

    async fn with_mode(pool: PgPool, mode: Mode) -> Self {
        let store = Store::open(pool).await.unwrap();
        let owner = store.create_user("owner", "password", Role::Streamer, None).await.unwrap().unwrap();
        let room = store.create_room(owner, "room", mode, "", None).await.unwrap();
        store.set_stream_key(room, "key", None).await.unwrap();
        let broadcast = store.create_broadcast(room, None).await.unwrap().unwrap();
        let media = FakeMedia::default();
        media.show(&[]);
        // The stage server stays unreachable unless a test shows a stage
        let stage = FakeStage::default();
        let mut reconciler = Reconciler::new(store.clone(), media.clone(), stage.clone(), "rtmp://srs/live".into());
        reconciler.round().await.unwrap();
        Self { store, media, stage, reconciler, owner, room, broadcast }
    }

    async fn live(pool: PgPool) -> Self {
        let mut stage = Self::new(pool).await;
        assert!(stage.store.accept_publisher(stage.room, "c1", KEY).await.unwrap());
        stage.media.show(&[(stage.room, "c1", true)]);
        stage.reconciler.round().await.unwrap();
        assert_eq!(stage.status(), Status::Live);
        stage
    }

    fn status(&self) -> Status {
        self.store.room(self.room).unwrap().status.unwrap()
    }

    /// Moves every stored time into the past.
    async fn wait(&self, seconds: i32) {
        sqlx::query(
            "UPDATE broadcasts SET created_at = created_at - make_interval(secs => $1), composite_at = composite_at - make_interval(secs => $1), publisher_at = publisher_at - make_interval(secs => $1),
             interrupted_at = interrupted_at - make_interval(secs => $1)",
        )
        .bind(f64::from(seconds))
        .execute(&self.store.pool)
        .await
        .unwrap();
        sqlx::query("UPDATE stage_members SET seen_at = seen_at - make_interval(secs => $1)")
            .bind(f64::from(seconds))
            .execute(&self.store.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE whip_credentials SET expires_at = expires_at - make_interval(secs => $1)")
            .bind(f64::from(seconds))
            .execute(&self.store.pool)
            .await
            .unwrap();
    }
}

#[sqlx::test]
async fn goes_live_only_when_a_picture_arrives(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    assert!(s.store.accept_publisher(s.room, "c1", KEY).await.unwrap());
    s.media.show(&[(s.room, "c1", false)]);
    assert!(s.reconciler.round().await.unwrap(), "still connecting");
    assert_eq!(s.status(), Status::Ready);
    s.media.show(&[(s.room, "c1", true)]);
    assert!(!s.reconciler.round().await.unwrap());
    assert_eq!(s.status(), Status::Live);
}

#[sqlx::test]
async fn publisher_returning_in_time_resumes(pool: PgPool) {
    let mut s = Setup::live(pool).await;
    assert!(s.store.publisher_lost(s.room, "c1").await.unwrap());
    s.media.show(&[]);
    s.wait(25).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted);
    assert!(s.store.accept_publisher(s.room, "c2", KEY).await.unwrap());
    s.media.show(&[(s.room, "c2", true)]);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Live);
}

#[sqlx::test]
async fn ends_after_the_grace_period_and_stays_ended(pool: PgPool) {
    let mut s = Setup::live(pool).await;
    s.store.publisher_lost(s.room, "c1").await.unwrap();
    s.media.show(&[]);
    s.wait(31).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Ended);

    assert!(!s.store.accept_publisher(s.room, "c2", KEY).await.unwrap());
    assert!(!s.store.publisher_lost(s.room, "c1").await.unwrap());
    s.media.show(&[(s.room, "c1", true)]);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Ended);
    assert_eq!(*s.media.disconnected.lock().unwrap(), ["c1"], "a publisher without a broadcast is disconnected");
}

#[sqlx::test]
async fn late_callback_of_an_old_connection_changes_nothing(pool: PgPool) {
    let s = Setup::live(pool).await;
    assert!(s.store.accept_publisher(s.room, "c2", KEY).await.unwrap());
    assert!(!s.store.publisher_lost(s.room, "c1").await.unwrap());
    assert_eq!(s.status(), Status::Live);
}

#[sqlx::test]
async fn repairs_a_lost_disconnect_callback(pool: PgPool) {
    let mut s = Setup::live(pool).await;
    s.media.show(&[]);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Live, "a publisher that just connected may not be listed yet");
    s.wait(4).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted);
}

#[sqlx::test]
async fn unreachable_media_server_ends_nothing(pool: PgPool) {
    let mut s = Setup::live(pool).await;
    s.store.publisher_lost(s.room, "c1").await.unwrap();
    s.media.fail();
    s.wait(3600).await;
    assert!(s.reconciler.round().await.is_err());
    assert_eq!(s.status(), Status::Interrupted);

    s.media.show(&[]);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted, "the grace period starts again");
    s.wait(31).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Ended);
}

#[sqlx::test]
async fn unused_broadcast_ends_after_30_minutes(pool: PgPool) {
    let mut s = Setup::new(pool).await;
    s.wait(1790).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Ready);
    s.wait(20).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Ended);
}

#[sqlx::test]
async fn expiring_and_returning_at_once_never_ends_a_broadcast_with_a_publisher(pool: PgPool) {
    let s = Setup::new(pool).await;
    for attempt in 0..30 {
        s.wait(1801).await;
        let returning = async {
            // Arrives at different steps of the other side
            for _ in 0..attempt % 5 {
                sqlx::query("SELECT 1").execute(&s.store.pool).await.unwrap();
            }
            s.store.accept_publisher(s.room, "c1", KEY).await.unwrap()
        };
        let (ended, is_accepted) = tokio::join!(s.store.end_expired(true), returning);
        assert_ne!(ended.unwrap().len() == 1, is_accepted);
        let latest = "SELECT status, publisher_id FROM broadcasts ORDER BY created_at DESC LIMIT 1";
        let (status, publisher): (Status, Option<String>) = sqlx::query_as(latest).fetch_one(&s.store.pool).await.unwrap();
        let expected = if is_accepted { (Status::Ready, Some("c1")) } else { (Status::Ended, None) };
        assert_eq!((status, publisher.as_deref()), expected);

        s.store.end_broadcast(s.room, &by(s.owner)).await.unwrap();
        s.store.create_broadcast(s.room, None).await.unwrap().unwrap();
    }
}

#[sqlx::test]
async fn a_room_has_one_active_broadcast(pool: PgPool) {
    let s = Setup::new(pool).await;
    let (a, b) = tokio::join!(s.store.create_broadcast(s.room, None), s.store.create_broadcast(s.room, None));
    assert!(a.unwrap().is_none() && b.unwrap().is_none());
    assert_eq!(s.store.end_broadcast(s.room, &by(s.owner)).await.unwrap().unwrap().reason, EndReason::Stopped);
    let (a, b) = tokio::join!(s.store.create_broadcast(s.room, None), s.store.create_broadcast(s.room, None));
    assert_ne!(a.unwrap().is_some(), b.unwrap().is_some());
}

#[sqlx::test]
async fn an_owner_has_one_active_broadcast_over_all_rooms(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let bob = add_user(&app, "bob", Role::Streamer).await;
    add_user(&app, "adm", Role::Admin).await;
    let (a, b) = (
        app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap(),
        app.store.create_room(ann, "b", Mode::Cohost, "", None).await.unwrap(),
    );
    let other = app.store.create_room(bob, "c", Mode::Standard, "", None).await.unwrap();
    let call = async |method: &str, room: Uuid, token: &str| {
        send(&app, method, &format!("/api/rooms/{room}/broadcast"), token, json!({})).await
    };

    let results = tokio::join!(call("POST", a, "ann"), call("POST", b, "ann"));
    let codes = [results.0.0, results.1.0];
    assert!(codes.contains(&StatusCode::CREATED) && codes.contains(&StatusCode::CONFLICT), "{codes:?}");
    let (busy, idle) = if codes[0] == StatusCode::CREATED { (a, b) } else { (b, a) };
    assert_eq!(call("POST", busy, "ann").await.1["error"], "broadcast_active");
    assert_eq!(call("POST", idle, "ann").await.1["error"], "other_broadcast_active");
    // The owner counts, not who starts it
    assert_eq!(call("POST", idle, "adm").await.1["error"], "other_broadcast_active");
    assert_eq!(call("POST", other, "bob").await.0, StatusCode::CREATED);

    assert_eq!(call("DELETE", busy, "ann").await.0, StatusCode::NO_CONTENT);
    assert_eq!(call("POST", idle, "ann").await.0, StatusCode::CREATED);
}

#[sqlx::test]
async fn publish_credentials_are_checked(pool: PgPool) {
    let s = Setup::new(pool).await;
    let accept = |client, credential| s.store.accept_publisher(s.room, client, credential);

    assert!(!accept("c", PublishCredential::StreamKey("wrong")).await.unwrap());
    s.store.set_stream_key(s.room, "new", None).await.unwrap();
    assert!(!accept("c", KEY).await.unwrap(), "revoked key");
    assert!(accept("c", PublishCredential::StreamKey("new")).await.unwrap());

    assert!(s.store.issue_whip(s.room, "t1").await.unwrap());
    let (a, b) = tokio::join!(accept("d", PublishCredential::Whip("t1")), accept("e", PublishCredential::Whip("t1")));
    assert_ne!(a.unwrap(), b.unwrap(), "a WHIP token works once");

    s.store.issue_whip(s.room, "t2").await.unwrap();
    s.wait(61).await;
    assert!(!accept("f", PublishCredential::Whip("t2")).await.unwrap(), "expired token");

    s.store.issue_whip(s.room, "t3").await.unwrap();
    s.store.end_broadcast(s.room, &by(s.owner)).await.unwrap();
    s.store.create_broadcast(s.room, None).await.unwrap().unwrap();
    assert!(!accept("g", PublishCredential::Whip("t3")).await.unwrap(), "token of an earlier broadcast");
}

fn edit(name: Option<&str>, mode: Option<Mode>) -> RoomEdit<'_> {
    RoomEdit { name, mode, ..RoomEdit::default() }
}

#[sqlx::test]
async fn mode_changes_only_without_an_active_broadcast(pool: PgPool) {
    let s = Setup::new(pool).await;
    assert_eq!(
        s.store.update_room(s.room, edit(Some("new"), Some(Mode::Standard)), None).await.unwrap(),
        Changed::Yes,
        "same mode"
    );
    assert_eq!(s.store.update_room(s.room, edit(Some("other"), Some(Mode::Cohost)), None).await.unwrap(), Changed::Busy);
    let room = s.store.room(s.room).unwrap();
    assert_eq!((room.name.as_str(), room.mode), ("new", Mode::Standard));

    s.store.end_broadcast(s.room, &by(s.owner)).await.unwrap();
    assert_eq!(s.store.update_room(s.room, edit(None, Some(Mode::Cohost)), None).await.unwrap(), Changed::Yes);
    let room = s.store.room(s.room).unwrap();
    assert_eq!((room.name.as_str(), room.mode), ("new", Mode::Cohost));
    assert_eq!(s.store.update_room(Uuid::new_v4(), edit(Some("x"), None), None).await.unwrap(), Changed::NotFound);
}

#[sqlx::test]
async fn deleted_room_is_gone(pool: PgPool) {
    let s = Setup::new(pool).await;
    assert_eq!(s.store.delete_room(s.room, None).await.unwrap(), Changed::Busy);
    s.store.end_broadcast(s.room, &by(s.owner)).await.unwrap();
    assert_eq!(s.store.delete_room(s.room, None).await.unwrap(), Changed::Yes);

    assert!(s.store.room(s.room).is_none());
    assert!(s.store.rooms(9, |_| true).is_empty());
    assert!(s.store.create_broadcast(s.room, None).await.unwrap().is_none());
    assert!(!s.store.set_stream_key(s.room, "new", None).await.unwrap());
    assert_eq!(s.store.update_room(s.room, edit(Some("x"), None), None).await.unwrap(), Changed::NotFound);
    assert_eq!(s.store.delete_room(s.room, None).await.unwrap(), Changed::NotFound);
}

#[sqlx::test]
async fn deleting_and_starting_at_once_never_leaves_a_broadcast_in_a_deleted_room(pool: PgPool) {
    let store = Store::open(pool).await.unwrap();
    let owner = store.create_user("owner", "password", Role::Streamer, None).await.unwrap().unwrap();
    for _ in 0..30 {
        let room = store.create_room(owner, "room", Mode::Standard, "", None).await.unwrap();
        let (deleted, started) = tokio::join!(store.delete_room(room, None), store.create_broadcast(room, None));
        assert_ne!(deleted.unwrap() == Changed::Yes, started.unwrap().is_some());
    }
}

async fn app(pool: PgPool) -> Arc<App> {
    app_with(pool, "/nonexistent".as_ref(), "http://127.0.0.1:9").await
}

async fn app_with(pool: PgPool, directory: &std::path::Path, telegram_url: &str) -> Arc<App> {
    app_from(pool, config(directory, telegram_url)).await
}

async fn app_from(pool: PgPool, config: Config) -> Arc<App> {
    let stage = LiveKit::new("http://127.0.0.1:9".into(), "k".into(), "s".into());
    Arc::new(App::new(Store::open(pool).await.unwrap(), stage, config))
}

fn config(directory: &std::path::Path, telegram_url: &str) -> Config {
    Config {
        playback_secret: "playback".into(),
        hook_secret: "hook".into(),
        stage_url: "wss://stage".into(),
        stage_verifier: TokenVerifier::with_api_key("k", "s"),
        alertmanager: Alertmanager {
            directory: directory.into(),
            url: "http://127.0.0.1:9".into(),
            callback: "http://api:8081/hooks/alerts?secret=hook".into(),
            writing: tokio::sync::Mutex::default(),
        },
        telegram_url: telegram_url.into(),
        has_cohost: true,
        transcoding: Transcoding {
            ffmpeg: "/nonexistent".into(),
            rtmp_url: "rtmp://srs".into(),
            limit: 2,
            keep: Duration::from_secs(60),
            start_within: Duration::from_secs(5),
        },
        taking: Taking {
            ffmpeg: "/nonexistent".into(),
            refresh: Duration::from_secs(25),
            max_age: Duration::from_secs(60),
            time_limit: Duration::from_secs(5),
            keep: Duration::from_secs(60),
        },
        exporting: Exporting {
            directory: directory.into(),
            ffmpeg: "/nonexistent".into(),
            time_limit: Duration::from_secs(20),
            reserve: 0,
        },
    }
}

/// A request from the web app, signed in unless `token` is empty.
fn request(method: &str, path: &str, token: &str) -> Builder {
    let request = Request::builder().method(method).uri(path).header("host", "livec").header("origin", "https://livec");
    let request = request.header("content-type", "application/json");
    if token.is_empty() { request } else { request.header("cookie", format!("other=1; __Host-livec={token}")) }
}

/// Sends a request with a JSON body.
async fn send(app: &Arc<App>, method: &str, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
    let request = request(method, path, token).body(Body::from(body.to_string())).unwrap();
    let response = public_router(app.clone()).oneshot(request).await.unwrap();
    let (status, bytes) = (response.status(), to_bytes(response.into_body(), 100_000).await.unwrap());
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// Tries to sign in; gives the cookie value or the error code.
async fn sign_in(app: &Arc<App>, username: &str, password: &str) -> Result<String, Value> {
    sign_in_from(app, "192.0.2.1", username, password).await
}

async fn sign_in_from(app: &Arc<App>, ip: &str, username: &str, password: &str) -> Result<String, Value> {
    let body = json!({ "username": username, "password": password }).to_string();
    let request = request("POST", "/api/session", "").header("x-real-ip", ip).header("user-agent", "Browser");
    let request = request.body(Body::from(body)).unwrap();
    let response = public_router(app.clone()).oneshot(request).await.unwrap();
    if let Some(cookie) = response.headers().get("set-cookie") {
        let (session, attributes) = cookie.to_str().unwrap().split_once("; ").unwrap();
        assert_eq!(attributes, "Max-Age=604800; Path=/; HttpOnly; Secure; SameSite=Lax");
        return Ok(session.strip_prefix("__Host-livec=").unwrap().to_owned());
    }
    let bytes = to_bytes(response.into_body(), 1000).await.unwrap();
    Err(serde_json::from_slice::<Value>(&bytes).unwrap()["error"].take())
}

/// The given fields of all audit entries, oldest first.
async fn audit(store: &Store, fields: &[&str]) -> Vec<Value> {
    let (entries, _) = store.audit_log(1, None, None).await.unwrap();
    let entries = entries.iter().rev().map(|entry| {
        let entry = serde_json::to_value(entry).unwrap();
        fields.iter().map(|field| entry[field].clone()).collect()
    });
    entries.collect()
}

/// Adds a user with the password `password`, signed in with the username as token.
async fn add_user(app: &App, name: &str, role: Role) -> Uuid {
    let id = app.store.create_user(name, "password", role, None).await.unwrap().unwrap();
    app.store.create_session(id, name, None).await.unwrap();
    id
}

#[sqlx::test]
async fn changes_need_a_session(pool: PgPool) {
    let app = app(pool).await;
    let admin = add_user(&app, "admin", Role::Admin).await;
    app.store.create_session(admin, "old", None).await.unwrap();
    sqlx::query("UPDATE sessions SET expires_at = now() WHERE token_hash = $1")
        .bind(hash("old"))
        .execute(&app.store.pool)
        .await
        .unwrap();
    for (token, expected) in [
        ("", StatusCode::UNAUTHORIZED),
        ("no", StatusCode::UNAUTHORIZED),
        ("old", StatusCode::UNAUTHORIZED),
        ("admin", StatusCode::CREATED),
    ] {
        let status = send(&app, "POST", "/api/rooms", token, json!({ "name": "a", "mode": "standard" })).await.0;
        assert_eq!(status, expected, "{token}");
    }
}

#[sqlx::test]
async fn other_sites_cannot_send_changes(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "admin", Role::Admin).await;
    for (method, origin, expected) in [
        ("POST", Some("https://livec"), StatusCode::CREATED),
        ("POST", Some("https://evil.livec"), StatusCode::FORBIDDEN),
        ("POST", Some("null"), StatusCode::FORBIDDEN),
        ("POST", None, StatusCode::FORBIDDEN),
        ("GET", None, StatusCode::OK),
    ] {
        let mut request = Request::builder().method(method).uri("/api/rooms").header("host", "livec");
        request = request.header("cookie", "__Host-livec=admin").header("content-type", "application/json");
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let request = request.body(Body::from(r#"{"name":"a","mode":"standard"}"#)).unwrap();
        let response = public_router(app.clone()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected, "{method} {origin:?}");
    }
}

#[sqlx::test]
async fn large_bodies_are_refused(pool: PgPool) {
    let app = app(pool).await;
    let password = "x".repeat(64 * 1024);
    let status = send(&app, "POST", "/api/session", "", json!({ "username": "a", "password": password })).await.0;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[sqlx::test]
async fn operators_sign_in_and_their_actions_are_recorded(pool: PgPool) {
    let app = app(pool).await;
    app.store.create_user("Admin", "password", Role::Admin, None).await.unwrap().unwrap();
    let call = async |method: &str, path: &str, token: &str, body: Value| send(&app, method, path, token, body).await;

    for (username, password) in [("admin", "no"), ("other", "password")] {
        assert_eq!(sign_in(&app, username, password).await, Err(json!("wrong_login")));
    }
    let token = &sign_in(&app, "admin", "password").await.unwrap();

    let (_, room) = call("POST", "/api/rooms", token, json!({ "name": "a", "mode": "cohost" })).await;
    let id = room["id"].as_str().unwrap();
    call("PATCH", &format!("/api/rooms/{id}"), token, json!({ "name": "b" })).await;
    call("POST", &format!("/api/rooms/{id}/broadcast"), token, json!({})).await;
    add_user(&app, "g", Role::Viewer).await;
    let seat = format!("/api/rooms/{id}/stage/seat");
    assert_eq!(call("POST", &seat, "g", json!({})).await.0, StatusCode::NO_CONTENT);
    let (_, members) = call("GET", &format!("/api/rooms/{id}/stage"), token, json!({})).await;
    let path = format!("/api/rooms/{id}/stage/members/{}", members[0]["id"].as_str().unwrap());
    call("POST", &format!("{path}/accept"), token, json!({})).await;
    assert_eq!(call("POST", &format!("{path}/accept"), token, json!({})).await.0, StatusCode::CONFLICT);
    call("DELETE", &path, token, json!({})).await;

    let room_path = format!("/api/rooms/{id}");
    for path in ["/api/audit", "/api/rooms", &format!("{room_path}/recordings")] {
        assert_eq!(call("GET", path, "", json!({})).await.0, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(call("GET", path, token, json!({})).await.0, StatusCode::OK, "{path}");
    }
    assert_eq!(call("POST", &seat, "", json!({})).await.0, StatusCode::UNAUTHORIZED);
    call("PATCH", &room_path, token, json!({ "name": "b" })).await;
    assert_eq!(call("DELETE", &format!("{room_path}/broadcast"), token, json!({})).await.0, StatusCode::NO_CONTENT);

    let refused = |detail| json!([null, "session.refuse", null, detail]);
    let entries = audit(&app.store, &["actor", "action", "room", "detail"]).await;
    let expected = json!([
        refused(json!({ "reason": "wrong_password", "user": "admin" })),
        refused(json!({ "reason": "unknown_user" })),
        ["admin", "session.create", null, null],
        ["admin", "room.create", "a", { "name": "a", "mode": "cohost" }],
        ["admin", "room.update", "b", { "changes": { "name": ["a", "b"] } }],
        ["admin", "broadcast.start", "b", null],
        ["g", "stage.request", "b", null],
        ["admin", "stage.accept", "b", { "guest": "g", "status": "accepted" }],
        ["admin", "stage.dismiss", "b", { "guest": "g", "status": "removed" }],
        ["admin", "broadcast.end", "b", { "reason": "stopped", "duration_ms": null }],
    ]);
    assert_eq!(json!(entries), expected, "a change to the same name is not a change");

    let (_, log) = call("GET", "/api/audit?page=1", token, json!({})).await;
    assert_eq!((&log["total"], &log["page_size"]), (&json!(10), &json!(20)));
    let end = &log["items"][0];
    assert_eq!((&end["actor_role"], &end["room_id"], &end["room_owner"]), (&json!("admin"), &json!(id), &json!("admin")));
    let start = &log["items"][7];
    assert_eq!((&start["action"], &start["ip"]), (&json!("session.create"), &json!("192.0.2.1")));
    assert_eq!(start["user_agent"], "Browser");
    assert!(start["request_id"].is_string());
    assert_eq!(call("GET", "/api/audit?page=2", token, json!({})).await.1["items"], json!([]));
    for (query, total) in
        [("kind=stage", 3), ("search=G", 3), ("search=192.0.2", 3), ("kind=stage&search=ADMIN", 3), ("search=%25", 0)]
    {
        assert_eq!(call("GET", &format!("/api/audit?{query}"), token, json!({})).await.1["total"], total, "{query}");
    }

    assert_eq!(call("DELETE", "/api/session", token, json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call("GET", "/api/audit", token, json!({})).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(audit(&app.store, &["actor", "action"]).await.last(), Some(&json!(["admin", "session.delete"])));

    app.store.delete_old_audit_entries().await.unwrap();
    assert_eq!(audit(&app.store, &[]).await.len(), 11);
    sqlx::query("UPDATE audit_log SET created_at = now() - interval '181 days' WHERE actor IS NULL")
        .execute(&app.store.pool)
        .await
        .unwrap();
    app.store.delete_old_audit_entries().await.unwrap();
    assert_eq!(audit(&app.store, &[]).await.len(), 9);
}

#[sqlx::test]
async fn the_service_records_what_happens_by_itself(pool: PgPool) {
    let mut s = Setup::live(pool).await;
    s.store.publisher_lost(s.room, "c1").await.unwrap();
    s.store.publisher_lost(s.room, "c1").await.unwrap();
    s.store.issue_whip(s.room, "token").await.unwrap();
    assert!(s.store.accept_publisher(s.room, "c2", PublishCredential::Whip("token")).await.unwrap());
    assert!(s.store.picture_seen(s.broadcast, "c2").await.unwrap());
    s.store.publisher_lost(s.room, "c2").await.unwrap();
    sqlx::query("UPDATE broadcasts SET interrupted_at = now() - interval '1 minute', live_at = now() - interval '1 hour'")
        .execute(&s.store.pool)
        .await
        .unwrap();
    s.media.show(&[]);
    s.reconciler.round().await.unwrap();

    let entries = audit(&s.store, &["actor", "action", "room", "ip", "detail"]).await;
    let by_itself = |action: &str, detail: Value| json!([null, action, "room", null, detail]);
    let (end, before) = entries.split_last().unwrap();
    assert_eq!(
        before,
        [
            by_itself("broadcast.connect", json!({ "source": "software" })),
            by_itself("broadcast.live", json!(null)),
            by_itself("broadcast.interrupt", json!(null)),
            by_itself("broadcast.connect", json!({ "source": "browser" })),
            by_itself("broadcast.resume", json!(null)),
            by_itself("broadcast.interrupt", json!(null)),
        ]
    );
    assert_eq!((&end[1], &end[4]["reason"]), (&json!("broadcast.end"), &json!("publisher_lost")));
    assert!(end[4]["duration_ms"].as_i64().unwrap() >= 3_600_000);
}

#[sqlx::test]
async fn rooms_change_through_the_api(pool: PgPool) {
    let app = app(pool).await;
    let admin = add_user(&app, "admin", Role::Admin).await;
    let room = app.store.create_room(admin, "room", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{room}");
    let call = async |method: &str, token: &str, body: Value| send(&app, method, &path, token, body).await.0;

    assert_eq!(call("PATCH", "no", json!({ "name": "b" })).await, StatusCode::UNAUTHORIZED);
    assert_eq!(call("DELETE", "no", json!({})).await, StatusCode::UNAUTHORIZED);
    assert_eq!(call("PATCH", "admin", json!({ "name": " " })).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(call("PATCH", "admin", json!({ "name": "b" })).await, StatusCode::NO_CONTENT);
    app.store.create_broadcast(room, None).await.unwrap();
    assert_eq!(call("PATCH", "admin", json!({ "mode": "cohost" })).await, StatusCode::CONFLICT);
    assert_eq!(call("DELETE", "admin", json!({})).await, StatusCode::CONFLICT);
    app.store.end_broadcast(room, &by(admin)).await.unwrap();
    assert_eq!(call("DELETE", "admin", json!({})).await, StatusCode::NO_CONTENT);
    assert_eq!(call("DELETE", "admin", json!({})).await, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn cohosting_needs_the_offer(pool: PgPool) {
    let without = Config { has_cohost: false, ..config("/nonexistent".as_ref(), "http://127.0.0.1:9") };
    let app = app_from(pool.clone(), without).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let standard = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let cohost = app.store.create_room(ann, "b", Mode::Cohost, "", None).await.unwrap();
    let [standard_path, cohost_path] = [standard, cohost].map(|id| format!("/api/rooms/{id}"));
    let start = format!("{cohost_path}/broadcast");
    let new = json!({ "name": "c", "mode": "cohost" });

    assert_eq!(send(&app, "GET", "/api/me", "ann", json!({})).await.1["cohost"], false);
    let refused = (StatusCode::CONFLICT, json!({ "error": "mode_unavailable" }));
    assert_eq!(send(&app, "POST", "/api/rooms", "ann", new.clone()).await, refused);
    assert_eq!(send(&app, "PATCH", &standard_path, "ann", json!({ "name": "x", "mode": "cohost" })).await, refused);
    assert_eq!(send(&app, "POST", &start, "ann", json!({})).await, refused);
    assert_eq!(app.store.room(standard).unwrap().name, "a");
    assert_eq!(app.store.rooms(9, |_| true).len(), 2);
    assert_eq!(app.store.room(cohost).unwrap().status, None);

    for change in [
        json!({ "name": "d" }),
        json!({ "name": "e", "mode": "cohost" }),
        json!({ "access": "password", "password": "secret" }),
        json!({ "access": "private", "mode": "cohost" }),
        json!({ "mode": "standard" }),
    ] {
        assert_eq!(send(&app, "PATCH", &cohost_path, "ann", change.clone()).await.0, StatusCode::NO_CONTENT, "{change}");
    }
    let room = app.store.room(cohost).unwrap();
    assert_eq!((room.name.as_str(), room.mode, room.access), ("e", Mode::Standard, Access::Private));
    assert_eq!(send(&app, "POST", &start, "ann", json!({})).await.0, StatusCode::CREATED);
    app.store.end_broadcast(cohost, &by(ann)).await.unwrap();

    // The web app keeps the answer to a sign-in as the current user
    let login = json!({ "username": "ann", "password": "password" });
    assert_eq!(send(&app, "POST", "/api/session", "", login.clone()).await.1["cohost"], false);

    let app = self::app(pool).await;
    assert_eq!(send(&app, "GET", "/api/me", "ann", json!({})).await.1["cohost"], true);
    let user = send(&app, "POST", "/api/session", "", login).await.1;
    assert_eq!((&user["username"], &user["cohost"]), (&json!("ann"), &json!(true)));
    assert_eq!(send(&app, "POST", "/api/rooms", "ann", new).await.0, StatusCode::CREATED);
    let change = json!({ "mode": "cohost" });
    assert_eq!(send(&app, "PATCH", &cohost_path, "ann", change).await.0, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "POST", &start, "ann", json!({})).await.0, StatusCode::CREATED);
}

#[sqlx::test]
async fn callbacks_check_secret_and_playback_signature(pool: PgPool) {
    let app = app(pool).await;
    let owner = add_user(&app, "owner", Role::Streamer).await;
    let room = app.store.create_room(owner, "room", Mode::Standard, "", None).await.unwrap();
    app.store.create_broadcast(room, None).await.unwrap();
    let expires = unix_now() + 60;
    let query = app.signer.query(room, "", expires);
    let old = app.signer.query(room, "", unix_now() - 1);
    let (live, replay) = (app.signer.live(room, expires), app.signer.replay(room, Uuid::new_v4(), expires));
    let store = app.store.clone();
    let router = internal_router(app);
    let id = room.to_string();
    let call_as = async |secret: &str, action: &str, [vhost, app, stream]: [&str; 3], param: String| {
        let body = json!({ "action": action, "client_id": "c", "vhost": vhost, "app": app, "stream": stream, "param": param });
        let request = Request::post(format!("/hooks/srs?secret={secret}")).header("content-type", "application/json");
        let response = router.clone().oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = response.status();
        let body: Value = serde_json::from_slice(&to_bytes(response.into_body(), 1000).await.unwrap()).unwrap();
        (status, body["code"].as_i64())
    };
    let names = [VHOST, "live", &*id];
    let call = async |secret: &str, action: &str, param: String| call_as(secret, action, names, param).await;

    assert_eq!(call("wrong", "on_play", format!("?{query}")).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call("hook", "on_play", format!("?{query}")).await.1, Some(0));
    assert_eq!(call("hook", "on_play", format!("app=live&stream={room}&{query}")).await.1, Some(0));
    assert_eq!(call("hook", "on_play", format!("?{old}")).await.1, Some(1));
    assert_eq!(call("hook", "on_play", String::new()).await.1, Some(1));
    let (whep, other) = (format!("app=live&stream={room}&{query}"), Uuid::new_v4());
    for changed in [
        format!("{whep}&stream={room}"),
        format!("{whep}&stream={other}"),
        format!("stream={other}&{whep}"),
        format!("app=live&stream={other}&{query}"),
        format!("app=other&{whep}"),
        format!("{whep}&vhost=other"),
        format!("{whep}&exp={}", expires + 1),
        format!("{whep}&%65xp={}", expires + 1),
        format!("app=live&stream={room}&exp={}&{query}", expires + 1),
        format!("{whep}&sig=00"),
        format!("app=live&stream={room}&sig=00&{query}"),
        format!("{whep}&action=publish"),
        format!("{whep}&user={other}"),
        format!("app=live&stream={room}&{old}"),
        format!("app=live&stream={room}"),
        format!("app=live&stream={room}&exp={expires}"),
        format!("?{query}&vhost=other"),
    ] {
        assert_eq!(call("hook", "on_play", changed.clone()).await.1, Some(1), "{changed}");
    }
    let upper = id.to_uppercase();
    let wrong_names = [["other", "live", &*id], [VHOST, "other", &*id], [VHOST, "live", &*upper]];
    for names in wrong_names {
        assert_eq!(call_as("hook", "on_play", names, format!("?{query}")).await.1, Some(1), "{names:?}");
    }
    let signature = |playlist: &str| playlist.rsplit('/').nth(1).unwrap().to_owned();
    for playlist in [&live, &replay] {
        let param = format!("?exp={expires}&sig={}", signature(playlist));
        assert_eq!(call("hook", "on_play", param).await.1, Some(1), "{playlist}");
    }

    let file = async |path: String| {
        let request = Request::get("/authorize/files").header("x-forwarded-uri", path).body(Body::empty()).unwrap();
        router.clone().oneshot(request).await.unwrap().status()
    };
    let connection = query.split_once("sig=").unwrap().1;
    for (path, other) in [(&live, &replay), (&replay, &live)] {
        let with = |wrong: &str| path.replace(&signature(path), wrong);
        assert_eq!(file(path.clone()).await, StatusCode::NO_CONTENT, "{path}");
        assert_eq!(file(with(&signature(other))).await, StatusCode::UNAUTHORIZED, "{path} with the signature of the other");
        assert_eq!(file(with(connection)).await, StatusCode::UNAUTHORIZED, "{path} with the signature of a connection");
    }

    assert_eq!(call("hook", "on_publish", "?key=".into()).await.1, Some(1), "a room without a key");
    store.set_stream_key(room, "key", None).await.unwrap();
    assert_eq!(call("hook", "on_publish", "?key=wrong".into()).await.1, Some(1));
    assert_eq!(call("hook", "on_publish", "?key=key&token=x".into()).await.1, Some(1));
    assert_eq!(call("hook", "on_publish", format!("?{query}")).await.1, Some(1), "an address for watching");
    for names in wrong_names {
        assert_eq!(call_as("hook", "on_publish", names, "?key=key".into()).await.1, Some(1), "{names:?}");
    }
    assert_eq!(call("hook", "on_publish", format!("app=live&stream={room}&key=key&vhost=other")).await.1, Some(1));
    assert_eq!(call("hook", "on_publish", format!("app=live&stream={room}&key=key")).await.1, Some(0));
    assert_eq!(call("hook", "on_publish", "?key=key".into()).await.1, Some(0));
}

#[sqlx::test]
async fn only_standard_rooms_play_over_whep(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    for mode in [Mode::Standard, Mode::Cohost] {
        let room = app.store.create_room(ann, "a", mode, "", None).await.unwrap();
        let playback = send(&app, "GET", &format!("/api/rooms/{room}"), "ann", json!({})).await.1["playback"].take();
        let query = playback["flv"].as_str().unwrap().split_once('?').unwrap().1;
        assert!(query.contains(&format!("&user={ann}&sig=")));
        let whep = format!("/rtc/v1/whep/?app=live&stream={room}&{query}");
        assert_eq!(playback["whep"], if mode == Mode::Standard { json!(whep) } else { Value::Null });
    }
}

impl Setup {
    /// A live co-host broadcast whose composite publishes as `c1`.
    async fn cohost_live(pool: PgPool) -> Self {
        let mut s = Self::with_mode(pool, Mode::Cohost).await;
        s.stage.show(s.broadcast, &["host"], false);
        assert!(s.reconciler.round().await.unwrap());
        assert_eq!(s.status(), Status::Ready);
        assert!(s.publish_composite("c1").await);
        s.stage.show(s.broadcast, &["host"], true);
        s.media.show(&[(s.room, "c1", true)]);
        s.reconciler.round().await.unwrap();
        assert_eq!(s.status(), Status::Live);
        s
    }

    /// Connects with the key of the composite that was started last.
    async fn publish_composite(&self, client: &str) -> bool {
        let url = self.stage.composites.lock().unwrap().last().unwrap().clone();
        let (target, key) = url.split_once("?composite=").unwrap();
        assert_eq!(target, format!("rtmp://srs/live/{}", self.room));
        self.store.accept_publisher(self.room, client, PublishCredential::Composite(key)).await.unwrap()
    }

    /// Adds a user who asks for a seat.
    async fn request(&self, name: &str) -> Uuid {
        let user = self.store.create_user(name, "password", Role::Viewer, None).await.unwrap().unwrap();
        assert_eq!(self.store.request_seat(self.broadcast, user, None).await.unwrap(), Some(true));
        self.store.seat(self.broadcast, user).await.unwrap().unwrap().id
    }

    async fn guest(&self) -> Uuid {
        let id = self.request("guest").await;
        assert_eq!(self.store.accept_member(self.broadcast, id, None).await.unwrap(), Accepted::Yes);
        id
    }

    async fn seat(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM stage_members WHERE id = $1").bind(id).fetch_one(&self.store.pool).await.unwrap()
    }
}

#[sqlx::test]
async fn only_the_composite_publishes_a_cohost_broadcast(pool: PgPool) {
    let s = Setup::cohost_live(pool).await;
    assert!(!s.store.accept_publisher(s.room, "obs", KEY).await.unwrap());
    assert!(!s.store.issue_whip(s.room, "t").await.unwrap());
    assert!(!s.store.accept_publisher(s.room, "x", PublishCredential::Composite("wrong")).await.unwrap());
}

#[sqlx::test]
async fn streamer_leaving_the_stage_interrupts_and_then_ends(pool: PgPool) {
    let mut s = Setup::cohost_live(pool).await;
    let guest = s.guest().await.to_string();
    s.stage.show(s.broadcast, &[&guest], true);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted);
    assert!(s.stage.removed.lock().unwrap().is_empty(), "guests stay on stage");

    s.stage.show(s.broadcast, &["host", &guest], true);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Live);

    s.stage.show(s.broadcast, &[&guest], true);
    s.reconciler.round().await.unwrap();
    s.wait(31).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Ended, "although the composite still publishes");
    s.reconciler.round().await.unwrap();
    assert_eq!(*s.stage.closed.lock().unwrap(), [s.broadcast.to_string()]);
    assert_eq!(*s.media.disconnected.lock().unwrap(), ["c1"]);
}

#[sqlx::test]
async fn failed_composite_is_restarted_with_a_new_key(pool: PgPool) {
    let mut s = Setup::cohost_live(pool).await;
    let old = s.stage.composites.lock().unwrap()[0].split_once('=').unwrap().1.to_owned();
    s.store.publisher_lost(s.room, "c1").await.unwrap();
    s.media.show(&[]);
    s.stage.show(s.broadcast, &["host"], false);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted);
    assert_eq!(s.stage.composites.lock().unwrap().len(), 2);
    assert!(!s.store.accept_publisher(s.room, "c1", PublishCredential::Composite(&old)).await.unwrap());
    assert!(s.publish_composite("c2").await);
    s.stage.show(s.broadcast, &["host"], true);
    s.media.show(&[(s.room, "c2", true)]);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Live);
}

#[sqlx::test]
async fn unreachable_stage_server_ends_nothing(pool: PgPool) {
    let mut s = Setup::cohost_live(pool).await;
    let guest = s.guest().await;
    s.stage.fail();
    s.wait(3600).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Live);
    s.store.host_lost(s.broadcast).await.unwrap();
    s.wait(3600).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted);

    s.stage.show(s.broadcast, &[], true);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.status(), Status::Interrupted, "the grace period starts again");
    assert_eq!(s.seat(guest).await, "accepted");
}

#[sqlx::test]
async fn stage_holds_three_guests_under_concurrent_accepts(pool: PgPool) {
    let s = Setup::with_mode(pool, Mode::Cohost).await;
    let mut requests = vec![];
    for i in 0..8 {
        requests.push(s.request(&format!("guest{i}")).await);
    }
    let tasks: Vec<_> = requests
        .into_iter()
        .map(|id| {
            let (store, broadcast) = (s.store.clone(), s.broadcast);
            tokio::spawn(async move { store.accept_member(broadcast, id, None).await.unwrap() })
        })
        .collect();
    let mut accepted = 0;
    for task in tasks {
        accepted += usize::from(task.await.unwrap() == Accepted::Yes);
    }
    assert_eq!(accepted, 3);
}

#[sqlx::test]
async fn only_seated_guests_stay_on_stage(pool: PgPool) {
    let mut s = Setup::cohost_live(pool).await;
    let (guest, waiting) = (s.guest().await, s.request("waiting").await);
    let people = [guest.to_string(), waiting.to_string(), "stranger".into()];
    s.stage.show(s.broadcast, &["host", &people[0], &people[1], &people[2]], true);
    s.reconciler.round().await.unwrap();
    assert_eq!(*s.stage.removed.lock().unwrap(), people[1..]);

    assert!(s.store.dismiss_member(s.broadcast, guest, None).await.unwrap());
    s.reconciler.round().await.unwrap();
    assert!(s.stage.removed.lock().unwrap().contains(&people[0]), "removed although the old token is still valid");
    assert_eq!(s.store.accept_member(s.broadcast, guest, None).await.unwrap(), Accepted::NoSuchRequest);
}

#[sqlx::test]
async fn absent_guest_frees_the_seat(pool: PgPool) {
    let mut s = Setup::cohost_live(pool).await;
    let guest = s.guest().await;
    s.stage.show(s.broadcast, &["host", &guest.to_string()], true);
    s.wait(50).await;
    s.reconciler.round().await.unwrap();
    s.stage.show(s.broadcast, &["host"], true);
    s.wait(50).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.seat(guest).await, "accepted");
    s.wait(20).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(s.seat(guest).await, "left");
    let left = json!([null, "stage.leave", "room", { "guest": "guest", "status": "left" }]);
    assert_eq!(audit(&s.store, &["actor", "action", "room", "detail"]).await.last(), Some(&left));
}

#[sqlx::test]
async fn requests_for_a_seat_are_limited(pool: PgPool) {
    let app = app(pool).await;
    let owner = add_user(&app, "owner", Role::Streamer).await;
    for name in ["ann", "bob"] {
        add_user(&app, name, Role::Viewer).await;
    }
    let room = app.store.create_room(owner, "room", Mode::Cohost, "", None).await.unwrap();
    app.store.create_broadcast(room, None).await.unwrap();
    let seat = format!("/api/rooms/{room}/stage/seat");
    for _ in 0..5 {
        assert_eq!(send(&app, "POST", &seat, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(send(&app, "DELETE", &seat, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    }
    let entries = audit(&app.store, &[]).await.len();
    let refused = (StatusCode::TOO_MANY_REQUESTS, json!({ "error": "too_many_requests" }));
    assert_eq!(send(&app, "POST", &seat, "ann", json!({})).await, refused);
    assert_eq!(send(&app, "DELETE", &seat, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(audit(&app.store, &[]).await.len(), entries);
    assert_eq!(send(&app, "POST", &seat, "bob", json!({})).await.0, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn crashed_composite_that_is_still_listed_is_replaced(pool: PgPool) {
    let mut s = Setup::cohost_live(pool).await;
    s.store.publisher_lost(s.room, "c1").await.unwrap();
    s.media.show(&[]);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.stage.composites.lock().unwrap().len(), 1, "a composite gets 20 s to publish");
    s.wait(21).await;
    s.reconciler.round().await.unwrap();
    assert_eq!(*s.stage.stopped.lock().unwrap(), ["e1"]);
    assert_eq!(s.stage.composites.lock().unwrap().len(), 2);
    s.reconciler.round().await.unwrap();
    assert_eq!(s.stage.composites.lock().unwrap().len(), 2, "the new one gets its time as well");
}

#[sqlx::test]
async fn roles_limit_what_users_can_do(pool: PgPool) {
    let app = app(pool).await;
    for (name, role) in [("ann", Role::Streamer), ("bob", Role::Streamer), ("vic", Role::Viewer), ("adm", Role::Admin)] {
        add_user(&app, name, role).await;
    }
    let (status, room) = send(&app, "POST", "/api/rooms", "ann", json!({ "name": "a", "mode": "cohost" })).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        send(&app, "POST", "/api/rooms", "vic", json!({ "name": "a", "mode": "standard" })).await.0,
        StatusCode::FORBIDDEN
    );

    let room = format!("/api/rooms/{}", room["id"].as_str().unwrap());
    let member = format!("{room}/stage/members/{}", Uuid::new_v4());
    let managing = [
        ("PATCH", room.clone()),
        ("DELETE", room.clone()),
        ("POST", format!("{room}/stream-key")),
        ("POST", format!("{room}/broadcast")),
        ("DELETE", format!("{room}/broadcast")),
        ("POST", format!("{room}/whip")),
        ("GET", format!("{room}/stage")),
        ("POST", format!("{room}/stage")),
        ("DELETE", member.clone()),
        ("POST", format!("{member}/accept")),
        ("POST", format!("{member}/mute")),
        ("GET", format!("{room}/mutes")),
        ("PUT", format!("{room}/mutes/{}", Uuid::new_v4())),
        ("DELETE", format!("{room}/mutes/{}", Uuid::new_v4())),
        ("DELETE", format!("{room}/announcement")),
        ("GET", format!("{room}/figures")),
        ("GET", format!("{room}/figures/{}", Uuid::new_v4())),
    ];
    for (method, path) in &managing {
        for token in ["bob", "vic"] {
            let status = send(&app, method, path, token, json!({ "name": "x" })).await.0;
            assert_eq!(status, StatusCode::FORBIDDEN, "{token} {method} {path}");
        }
    }
    let ban = format!("/api/users/{}/ban", Uuid::new_v4());
    for (method, path) in [
        ("GET", "/api/users"),
        ("POST", "/api/users"),
        ("GET", "/api/audit"),
        ("GET", "/api/notifications/channels"),
        ("POST", "/api/notifications/channels"),
        ("GET", "/api/notifications/deliveries"),
        ("GET", "/api/blocked-words"),
        ("PUT", "/api/blocked-words"),
        ("GET", "/api/reports"),
        ("POST", "/api/reports/1/settle"),
        ("PUT", &ban),
        ("DELETE", &ban),
    ] {
        let user = json!({ "username": "x", "password": "long password", "role": "admin" });
        for token in ["ann", "vic"] {
            assert_eq!(send(&app, method, path, token, user.clone()).await.0, StatusCode::FORBIDDEN, "{token} {method} {path}");
        }
        assert_ne!(send(&app, method, path, "adm", user).await.0, StatusCode::FORBIDDEN);
    }

    // The owner and admins manage; the owner's name is not for others
    for (token, can_manage, owner) in
        [("ann", true, json!("ann")), ("adm", true, json!("ann")), ("bob", false, json!(null)), ("vic", false, json!(null))]
    {
        let (_, rooms) = send(&app, "GET", "/api/rooms", token, json!({})).await;
        assert_eq!((&rooms[0]["can_manage"], &rooms[0]["owner"]), (&json!(can_manage), &owner), "{token}");
    }
    assert_eq!(send(&app, "PATCH", &room, "ann", json!({ "name": "b" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "POST", &format!("{room}/broadcast"), "adm", json!({})).await.0, StatusCode::CREATED);
    assert_eq!(send(&app, "POST", &format!("{room}/stage/seat"), "vic", json!({})).await.0, StatusCode::NO_CONTENT);

    // Everybody sees every room on the start page; the other lists are for managing
    send(&app, "POST", "/api/rooms", "bob", json!({ "name": "c", "mode": "standard" })).await;
    for (token, scope, expected) in [
        ("vic", "watch", Some(2)),
        ("ann", "own", Some(1)),
        ("adm", "own", Some(0)),
        ("adm", "all", Some(2)),
        ("ann", "all", None),
    ] {
        let (_, rooms) = send(&app, "GET", &format!("/api/rooms?scope={scope}"), token, json!({})).await;
        assert_eq!(rooms.as_array().map(Vec::len), expected, "{token} {scope}");
    }
}

#[sqlx::test]
async fn admins_manage_users(pool: PgPool) {
    let app = app(pool).await;
    let admin = add_user(&app, "adm", Role::Admin).await;
    let new = |username: &str, password: &str| json!({ "username": username, "password": password, "role": "streamer" });
    let long = "x".repeat(33);
    for (username, password, error) in [
        ("", "long password", "invalid_username"),
        ("a b", "long password", "invalid_username"),
        (&long, "long password", "invalid_username"),
        ("ann", "too short", "password_length"),
        ("ann", "Basketball", "password_common"),
    ] {
        let (status, body) = send(&app, "POST", "/api/users", "adm", new(username, password)).await;
        assert_eq!((status, body), (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": error })));
    }
    let (status, user) = send(&app, "POST", "/api/users", "adm", new(" Ann ", "long password")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(send(&app, "POST", "/api/users", "adm", new("ANN", "long password")).await.0, StatusCode::CONFLICT);
    let path = format!("/api/users/{}", user["id"].as_str().unwrap());

    let token = sign_in(&app, "aNN", "long password").await.unwrap();
    let me = send(&app, "GET", "/api/me", &token, json!({})).await.1;
    assert_eq!((&me["username"], &me["role"]), (&json!("ann"), &json!("streamer")));
    let new_room = json!({ "name": "a", "mode": "standard" });
    let (_, room) = send(&app, "POST", "/api/rooms", &token, new_room.clone()).await;

    // A new role works at once
    assert_eq!(send(&app, "PATCH", &path, "adm", json!({ "role": "viewer" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "POST", "/api/rooms", &token, new_room).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send(&app, "GET", "/api/rooms", &token, json!({})).await.1[0]["can_manage"], false);

    // Changing the own password keeps this session and ends the others
    let other = sign_in(&app, "ann", "long password").await.unwrap();
    assert_eq!(send(&app, "GET", "/api/me", &other, json!({})).await.0, StatusCode::OK);
    let change = |current: &str, new: &str| json!({ "current": current, "new": new });
    let own = "/api/me/password";
    for (current, new, error) in
        [("wrong", "long password 2", "wrong_password"), ("long password", "too short", "password_length")]
    {
        assert_eq!(send(&app, "PUT", own, &token, change(current, new)).await.1, json!({ "error": error }));
    }
    let status = send(&app, "PUT", own, &token, change("long password", "long password 2")).await.0;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "GET", "/api/me", &token, json!({})).await.0, StatusCode::OK);
    assert_eq!(send(&app, "GET", "/api/me", &other, json!({})).await.0, StatusCode::UNAUTHORIZED);
    assert!(sign_in(&app, "ann", "long password").await.is_err());

    // A reset ends every session
    let status = send(&app, "PATCH", &path, "adm", json!({ "password": "long password 3" })).await.0;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "GET", "/api/me", &token, json!({})).await.0, StatusCode::UNAUTHORIZED);
    let token = sign_in(&app, "ann", "long password 3").await.unwrap();
    assert_eq!(send(&app, "GET", "/api/me", &token, json!({})).await.0, StatusCode::OK);

    // One admin always remains
    let own = format!("/api/users/{admin}");
    assert_eq!(send(&app, "PATCH", &own, "adm", json!({ "role": "viewer" })).await.0, StatusCode::CONFLICT);
    assert_eq!(send(&app, "DELETE", &own, "adm", json!({})).await.0, StatusCode::CONFLICT);

    // Rooms of a deleted user stay for admins
    assert_eq!(send(&app, "DELETE", &path, "adm", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "DELETE", &path, "adm", json!({})).await.0, StatusCode::NOT_FOUND);
    assert_eq!(send(&app, "GET", "/api/me", &token, json!({})).await.0, StatusCode::UNAUTHORIZED);
    let room = format!("/api/rooms/{}", room["id"].as_str().unwrap());
    assert_eq!(send(&app, "PATCH", &room, "adm", json!({ "name": "c" })).await.0, StatusCode::NO_CONTENT);

    let (_, log) = send(&app, "GET", "/api/audit", "adm", json!({})).await;
    let actions: Vec<_> = log["items"].as_array().unwrap().iter().filter_map(|e| e["action"].as_str()).collect();
    assert_eq!(
        actions[..9],
        [
            "room.update",
            "user.delete",
            "session.create",
            "user.update",
            "session.refuse",
            "user.change_password",
            "user.refuse_password",
            "session.create",
            "user.update"
        ]
    );
    assert_eq!(log["items"][8]["detail"]["changes"], json!({ "role": ["streamer", "viewer"] }));
    assert_eq!(log["items"][6]["actor"], "ann");
    assert!(!log.to_string().contains("long password"));
}

#[sqlx::test]
async fn wrong_passwords_pause_an_address_for_a_while(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "ann", Role::Viewer).await;
    let (attacker, neighbor) = ("2001:db8:1:2::1", "2001:db8:1:2:ffff::9");
    for number in 0..19 {
        assert_eq!(sign_in_from(&app, attacker, &format!("user{number}"), "no").await, Err(json!("wrong_login")));
    }
    // An own account does not give new attempts
    assert!(sign_in_from(&app, attacker, "ann", "password").await.is_ok());
    assert_eq!(sign_in_from(&app, neighbor, "ann", "no").await, Err(json!("wrong_login")));
    for ip in [attacker, neighbor, attacker] {
        assert_eq!(sign_in_from(&app, ip, "ann", "password").await, Err(json!("too_many_passwords")));
    }
    // Nobody else is locked out
    for ip in ["2001:db8:1:3::1", "192.0.2.7"] {
        assert!(sign_in_from(&app, ip, "ann", "password").await.is_ok());
    }
    assert_eq!(send(&app, "GET", "/api/me", "ann", json!({})).await.0, StatusCode::OK);

    let (_, paused) = app.store.audit_log(1, Some("session"), None).await.unwrap();
    assert_eq!(paused, 20 + 3 + 1, "a pause has one entry");
}

/// Follows a chat and gives one event per call.
struct Follower(axum::body::BodyDataStream);

impl Follower {
    async fn new(app: &Arc<App>, room: &str, token: &str) -> Self {
        let request = request("GET", &format!("{room}/messages"), token).body(Body::empty()).unwrap();
        let response = public_router(app.clone()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        Self(response.into_body().into_data_stream())
    }

    async fn next(&mut self) -> Value {
        let chunk = tokio::time::timeout(Duration::from_secs(5), self.0.next()).await.unwrap().unwrap().unwrap();
        let text = std::str::from_utf8(&chunk).unwrap();
        serde_json::from_str(text.strip_prefix("data: ").unwrap().trim_end()).unwrap()
    }
}

#[sqlx::test]
async fn chat_reaches_everybody_and_is_moderated(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let vic = add_user(&app, "vic", Role::Viewer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let bob = add_user(&app, "bob", Role::Streamer).await;
    let other = app.store.create_room(bob, "other", Mode::Standard, "", None).await.unwrap();
    let room = format!("/api/rooms/{id}");
    let messages = format!("{room}/messages");
    let post = async |room: &str, token: &str, text: &str| {
        send(&app, "POST", &format!("{room}/messages"), token, json!({ "text": text })).await.0
    };

    let mut follower = Follower::new(&app, &room, "ann").await;
    assert_eq!(follower.next().await, json!({ "type": "history", "messages": [] }));

    for text in ["  ", &"x".repeat(201)] {
        assert_eq!(post(&room, "vic", text).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(post(&format!("/api/rooms/{other}"), "ann", "elsewhere").await, StatusCode::NO_CONTENT);
    assert_eq!(post(&room, "vic", " hi ").await, StatusCode::NO_CONTENT);
    let event = follower.next().await;
    assert_eq!((&event["message"]["username"], &event["message"]["text"]), (&json!("vic"), &json!("hi")));
    assert_eq!(event["message"]["user_id"], json!(vic));

    // A muted user can read but not write, only in this room
    let mute = format!("{room}/mutes/{vic}");
    assert_eq!(send(&app, "PUT", &mute, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "PUT", &mute, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(post(&room, "vic", "again").await, StatusCode::CONFLICT);
    assert_eq!(post(&format!("/api/rooms/{other}"), "vic", "there").await, StatusCode::NO_CONTENT);
    let muted = send(&app, "GET", &format!("{room}/mutes"), "ann", json!({})).await.1;
    assert_eq!(muted, json!([{ "id": vic, "username": "vic" }]));
    assert_eq!(send(&app, "DELETE", &mute, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(post(&room, "vic", "back").await, StatusCode::NO_CONTENT);
    assert_eq!(follower.next().await["message"]["text"], "back");

    // Only through the room it belongs to
    let message = event["message"]["id"].as_i64().unwrap();
    let elsewhere = format!("/api/rooms/{other}/messages/{message}");
    assert_eq!(send(&app, "DELETE", &elsewhere, "bob", json!({})).await.0, StatusCode::CONFLICT);
    assert_eq!(send(&app, "DELETE", &format!("{messages}/{message}"), "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(follower.next().await, json!({ "type": "delete", "id": message }));

    // Whoever connects later gets what is left, also of deleted users
    app.store.delete_user(vic, None).await.unwrap();
    let history = Follower::new(&app, &room, "ann").await.next().await;
    assert_eq!(history["messages"].as_array().unwrap().len(), 1);
    assert_eq!((&history["messages"][0]["text"], &history["messages"][0]["user_id"]), (&json!("back"), &json!(null)));

    // Old messages go away
    sqlx::query("UPDATE messages SET created_at = now() - interval '31 days' WHERE text = 'back'")
        .execute(&app.store.pool)
        .await
        .unwrap();
    app.store.delete_old_messages(30).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM messages").fetch_one(&app.store.pool).await.unwrap();
    assert_eq!(left, 2);
}

#[sqlx::test]
async fn the_chat_goes_on_and_marks_broadcasts(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    app.store.set_stream_key(id, "key", None).await.unwrap();
    let room = format!("/api/rooms/{id}");
    let messages = format!("{room}/messages");
    assert_eq!(send(&app, "POST", &messages, "ann", json!({ "text": "soon" })).await.0, StatusCode::NO_CONTENT);

    let mut follower = Follower::new(&app, &room, "ann").await;
    follower.next().await;
    let show = async |client: &str| {
        let broadcast = app.store.create_broadcast(id, None).await.unwrap().unwrap();
        app.store.accept_publisher(id, client, KEY).await.unwrap();
        app.store.picture_seen(broadcast, client).await.unwrap();
        broadcast
    };
    let broadcast = show("c1").await;
    let live = follower.next().await;
    assert_eq!(live["message"]["kind"], "live");
    // Coming back is no new start
    app.store.publisher_lost(id, "c1").await.unwrap();
    app.store.accept_publisher(id, "c2", KEY).await.unwrap();
    app.store.picture_seen(broadcast, "c2").await.unwrap();
    app.store.end_broadcast(id, &by(ann)).await.unwrap();
    assert_eq!(follower.next().await["message"]["kind"], "ended");
    // Nobody saw this one
    app.store.create_broadcast(id, None).await.unwrap();
    app.store.end_broadcast(id, &by(ann)).await.unwrap();
    show("c3").await;
    app.store.ban_user(ann, None).await.unwrap();

    let history = app.store.messages(id).await.unwrap();
    let kinds: Vec<_> = history.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(kinds, ["message", "live", "ended", "live", "ended"]);
    let mark = live["message"]["id"].as_i64().unwrap();
    assert!(!app.store.delete_message(id, mark, None, None).await.unwrap(), "marks stay");

    let bob = add_user(&app, "bob", Role::Streamer).await;
    let gone = app.store.create_room(bob, "gone", Mode::Standard, "", None).await.unwrap();
    app.store.delete_room(gone, None).await.unwrap();
    let path = format!("/api/rooms/{gone}/messages");
    assert_eq!(send(&app, "POST", &path, "bob", json!({ "text": "a" })).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn chat_needs_a_session_and_limits_the_pace(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{id}/messages");
    for method in ["GET", "POST"] {
        assert_eq!(send(&app, method, &path, "", json!({ "text": "a" })).await.0, StatusCode::UNAUTHORIZED);
    }
    let room = format!("/api/rooms/{id}");
    let mut followers = vec![];
    for _ in 0..5 {
        assert_eq!(send(&app, "POST", &path, "ann", json!({ "text": "a" })).await.0, StatusCode::NO_CONTENT);
        followers.push(Follower::new(&app, &room, "ann").await);
    }
    assert_eq!(send(&app, "GET", &path, "ann", json!({})).await.1, json!({ "error": "too_many_connections" }));
    followers.pop();
    Follower::new(&app, &room, "ann").await;
    assert_eq!(send(&app, "POST", &path, "ann", json!({ "text": "a" })).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test]
async fn bans_and_deletions_end_what_a_user_does(pool: PgPool) {
    let app = app(pool).await;
    let admin = add_user(&app, "adm", Role::Admin).await;
    let host = add_user(&app, "host", Role::Streamer).await;
    let stage = app.store.create_room(host, "stage", Mode::Cohost, "", None).await.unwrap();
    app.store.create_broadcast(stage, None).await.unwrap();
    let room = |id: Uuid| app.store.room(id).unwrap();

    for (method, suffix) in [("PUT", "/ban"), ("DELETE", "")] {
        let ann = add_user(&app, "ann", Role::Streamer).await;
        let own = app.store.create_room(ann, "own", Mode::Standard, "", None).await.unwrap();
        app.store.create_broadcast(own, None).await.unwrap();
        let (seat, members) = (format!("/api/rooms/{stage}/stage/seat"), format!("/api/rooms/{stage}/stage"));
        assert_eq!(send(&app, "GET", &seat, "ann", json!({})).await.1, json!({ "status": null }));
        for _ in 0..2 {
            assert_eq!(send(&app, "POST", &seat, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
        }
        let waiting = send(&app, "GET", &members, "host", json!({})).await.1;
        assert_eq!(waiting.as_array().unwrap().len(), 1, "one request per user");
        assert_eq!((&waiting[0]["name"], &waiting[0]["status"]), (&json!("ann"), &json!("requested")));
        let member = waiting[0]["id"].as_str().unwrap();
        let accept = format!("/api/rooms/{stage}/stage/members/{member}/accept");
        assert_eq!(send(&app, "POST", &accept, "host", json!({})).await.0, StatusCode::NO_CONTENT);
        let accepted = send(&app, "GET", &seat, "ann", json!({})).await.1;
        assert_eq!((&accepted["status"], &accepted["url"]), (&json!("accepted"), &json!("wss://stage")));

        let path = format!("/api/users/{ann}{suffix}");
        assert_eq!(send(&app, method, &path, "adm", json!({})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(send(&app, "GET", "/api/me", "ann", json!({})).await.0, StatusCode::UNAUTHORIZED);
        let ended = room(own);
        assert_eq!((ended.status, ended.end_reason), (Some(Status::Ended), Some(EndReason::Forced)));
        assert_eq!(send(&app, "GET", &members, "host", json!({})).await.1, json!([]));

        // Others go on
        assert_eq!(room(stage).status, Some(Status::Ready));
        assert_eq!(send(&app, "GET", "/api/me", "host", json!({})).await.0, StatusCode::OK);

        if suffix == "/ban" {
            assert_eq!(sign_in(&app, "ann", "password").await, Err(json!("banned")));
            assert_eq!(sign_in(&app, "ann", "wrong").await, Err(json!("wrong_login")));
            let users = send(&app, "GET", "/api/users", "adm", json!({})).await.1;
            let banned: Vec<_> = users.as_array().unwrap().iter().map(|u| u["is_banned"].as_bool().unwrap()).collect();
            assert_eq!(banned, [false, false, true]);
            assert_eq!(send(&app, "DELETE", &path, "adm", json!({})).await.0, StatusCode::NO_CONTENT);
            assert!(sign_in(&app, "ann", "password").await.is_ok());
            app.store.delete_user(ann, None).await.unwrap();
        }
    }
    let own = format!("/api/users/{admin}/ban");
    assert_eq!(send(&app, "PUT", &own, "adm", json!({})).await.0, StatusCode::CONFLICT);
}

#[sqlx::test]
async fn taking_the_streamer_role_away_ends_the_broadcast(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "adm", Role::Admin).await;
    let host = add_user(&app, "host", Role::Streamer).await;
    let stage = app.store.create_room(host, "stage", Mode::Cohost, "", None).await.unwrap();
    let show = app.store.create_broadcast(stage, None).await.unwrap().unwrap();

    for (name, role, old) in [("ann", Role::Streamer, "streamer"), ("bob", Role::Admin, "admin")] {
        let user = add_user(&app, name, role).await;
        let own = app.store.create_room(user, name, Mode::Standard, "", None).await.unwrap();
        app.store.set_stream_key(own, "key", None).await.unwrap();
        let broadcast = app.store.create_broadcast(own, None).await.unwrap().unwrap();
        assert!(app.store.accept_publisher(own, "c1", KEY).await.unwrap());
        assert!(app.store.picture_seen(broadcast, "c1").await.unwrap());
        app.store.request_seat(show, user, None).await.unwrap();
        let member = app.store.seat(show, user).await.unwrap().unwrap().id;
        assert_eq!(app.store.accept_member(show, member, None).await.unwrap(), Accepted::Yes);

        let path = format!("/api/users/{user}");
        assert_eq!(send(&app, "PATCH", &path, "adm", json!({ "role": "viewer" })).await.0, StatusCode::NO_CONTENT);
        let ended = app.store.room(own).unwrap();
        assert_eq!((ended.status, ended.end_reason), (Some(Status::Ended), Some(EndReason::Forced)), "{old}");
        assert!(!app.store.accept_publisher(own, "c2", KEY).await.unwrap(), "the key is no longer accepted");
        assert_eq!(app.store.messages(own).await.unwrap().last().unwrap().kind, "ended");
        assert!(app.wake.notified().now_or_never().is_some());

        let entries = audit(&app.store, &["actor", "action", "room", "detail"]).await;
        let (update, end) = (&entries[entries.len() - 2], &entries[entries.len() - 1]);
        let detail = json!({ "user": name, "changes": { "role": [old, "viewer"] }, "is_password_reset": false });
        assert_eq!(update, &json!(["adm", "user.update", null, detail]));
        assert_eq!((&end[0], &end[1], &end[2]), (&json!("adm"), &json!("broadcast.end"), &json!(name)));
        assert_eq!(end[3]["reason"], "forced");

        // Viewers may be guests
        let seat = send(&app, "GET", &format!("/api/rooms/{stage}/stage/seat"), name, json!({})).await.1;
        assert_eq!(seat["status"], "accepted");
        assert_eq!(app.store.room(stage).unwrap().status, Some(Status::Ready));
    }
}

#[sqlx::test]
async fn other_changes_of_a_user_end_nothing(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "adm", Role::Admin).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let own = app.store.create_room(ann, "own", Mode::Standard, "", None).await.unwrap();
    app.store.set_stream_key(own, "key", None).await.unwrap();
    app.store.create_broadcast(own, None).await.unwrap();
    let path = format!("/api/users/{ann}");
    for change in [
        json!({ "role": "streamer" }),
        json!({ "role": "admin" }),
        json!({ "role": "streamer" }),
        json!({ "password": "long password" }),
    ] {
        assert_eq!(send(&app, "PATCH", &path, "adm", change.clone()).await.0, StatusCode::NO_CONTENT);
        assert_eq!(app.store.room(own).unwrap().status, Some(Status::Ready), "{change}");
        assert!(app.store.accept_publisher(own, "c1", KEY).await.unwrap(), "{change}");
    }
    assert!(!audit(&app.store, &["action"]).await.contains(&json!(["broadcast.end"])));
}

#[sqlx::test]
async fn the_owner_learns_who_ended_the_broadcast(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "adm", Role::Admin).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{id}/broadcast");
    for (token, reason) in [("ann", EndReason::Stopped), ("adm", EndReason::Forced)] {
        app.store.create_broadcast(id, None).await.unwrap();
        assert_eq!(send(&app, "DELETE", &path, token, json!({})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(app.store.room(id).unwrap().end_reason, Some(reason));
    }
    // Active rooms come first, even older ones
    app.store.create_broadcast(id, None).await.unwrap();
    app.store.create_room(ann, "newer", Mode::Standard, "", None).await.unwrap();
    assert_eq!(app.store.rooms(1, |_| true)[0].id, id);
}

#[sqlx::test]
async fn hosts_set_a_pause_between_messages(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let room = format!("/api/rooms/{id}");
    let set =
        async |token: &str, seconds: i32| send(&app, "PATCH", &room, token, json!({ "chat_pause_seconds": seconds })).await.0;
    let post = async |token: &str| send(&app, "POST", &format!("{room}/messages"), token, json!({ "text": "a" })).await;

    assert_eq!(set("vic", 30).await, StatusCode::FORBIDDEN);
    for seconds in [-1, 301] {
        assert_eq!(set("ann", seconds).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(set("ann", 30).await, StatusCode::NO_CONTENT);
    assert_eq!(send(&app, "GET", &room, "vic", json!({})).await.1["room"]["chat_pause_seconds"], 30);
    assert_eq!(post("vic").await.0, StatusCode::NO_CONTENT);
    assert_eq!(post("vic").await, (StatusCode::TOO_MANY_REQUESTS, json!({ "error": "chat_pause" })));
    for _ in 0..2 {
        assert_eq!(post("ann").await.0, StatusCode::NO_CONTENT, "the host does not wait");
    }
    set("ann", 0).await;
    assert_eq!(post("vic").await.0, StatusCode::NO_CONTENT);
    let entries = audit(&app.store, &["action", "detail"]).await;
    assert_eq!(entries[0], json!(["room.update", { "changes": { "chat_pause_seconds": [0, 30] } }]));
}

#[sqlx::test]
async fn people_take_back_only_their_own_messages(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let messages = format!("/api/rooms/{id}/messages");
    for token in ["ann", "vic"] {
        send(&app, "POST", &messages, token, json!({ "text": token })).await;
    }
    let ids: Vec<i64> = app.store.messages(id).await.unwrap().iter().map(|m| m.id).collect();
    let remove = async |message: i64| send(&app, "DELETE", &format!("{messages}/{message}"), "vic", json!({})).await.0;
    assert_eq!(remove(ids[0]).await, StatusCode::CONFLICT);
    assert_eq!(remove(ids[1]).await, StatusCode::NO_CONTENT);
    assert_eq!(app.store.messages(id).await.unwrap().len(), 1);
    let entries = audit(&app.store, &["actor", "action", "detail"]).await;
    assert_eq!(entries, [json!(["vic", "chat.delete_message", { "user": "vic", "text": "vic" }])]);
}

#[sqlx::test]
async fn a_room_has_a_description(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "ann", Role::Streamer).await;
    let long = "x".repeat(501);
    let create = async |text: &str| {
        send(&app, "POST", "/api/rooms", "ann", json!({ "name": "a", "mode": "standard", "description": text })).await
    };
    assert_eq!(create(&long).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, created) = create(" every\nFriday ").await;
    let room = format!("/api/rooms/{}", created["id"].as_str().unwrap());
    let read = async || send(&app, "GET", &room, "ann", json!({})).await.1["room"]["description"].take();
    assert_eq!(read().await, "every\nFriday");
    let change = async |text: &str| send(&app, "PATCH", &room, "ann", json!({ "description": text })).await.0;
    assert_eq!(change(&long).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(change("").await, StatusCode::NO_CONTENT);
    assert_eq!(read().await, "");
}

async fn metrics(app: &Arc<App>) -> String {
    let request = Request::get("/metrics").body(Body::empty()).unwrap();
    let response = internal_router(app.clone()).oneshot(request).await.unwrap();
    String::from_utf8(to_bytes(response.into_body(), 100_000).await.unwrap().to_vec()).unwrap()
}

/// Gives the value of a measurement without labels.
fn measured(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' ')?.parse().ok())
}

#[sqlx::test]
async fn background_work_is_measured_from_the_start(pool: PgPool) {
    let before = unix_now();
    let text = metrics(&app(pool).await).await;
    for name in ["livec_reconcile_success_timestamp_seconds", "livec_recorder_success_timestamp_seconds"] {
        assert!(measured(&text, name).is_some_and(|time| (before..=unix_now()).contains(&time)), "{name} in\n{text}");
    }
    assert_eq!(measured(&text, "livec_replay_failures_total"), Some(0), "{text}");
    for name in ["livec_replays_waiting", "livec_recordings_free_bytes"] {
        assert!(!text.lines().any(|line| line.starts_with(name)), "{name} in\n{text}");
    }
}

#[sqlx::test]
async fn only_complete_reconcile_rounds_are_measured(pool: PgPool) {
    let mut s = Setup::live(pool).await;
    let measured = s.store.background.reconciled.clone();
    measured.set(1);
    s.media.fail();
    assert!(s.reconciler.round().await.is_err());
    assert_eq!(measured.get(), 1, "without SRS");

    s.media.show(&[(s.room, "c", true)]);
    s.stage.fail();
    let before = unix_now();
    s.reconciler.round().await.unwrap();
    assert!(measured.get() >= before, "without LiveKit");

    measured.set(1);
    sqlx::query("ALTER TABLE rooms RENAME TO hidden").execute(&s.store.pool).await.unwrap();
    assert!(s.reconciler.round().await.is_err());
    assert_eq!(measured.get(), 1, "without the database");
}

#[sqlx::test]
async fn people_and_playback_are_counted(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    app.store.create_broadcast(id, None).await.unwrap();
    let room = format!("/api/rooms/{id}");
    let _followers = [
        Follower::new(&app, &room, "ann").await,
        Follower::new(&app, &room, "vic").await,
        Follower::new(&app, &room, "vic").await,
    ];
    assert_eq!(send(&app, "GET", &room, "vic", json!({})).await.1["room"]["online"], 1, "without the owner, each user once");
    assert_eq!(send(&app, "GET", "/api/rooms", "vic", json!({})).await.1[0]["online"], 1);

    let report = async |token: &str, playing: u32, first: Value| {
        let body = json!({ "playing_ms": playing, "stalled_ms": 500, "first_picture_ms": first });
        send(&app, "POST", &format!("{room}/playback"), token, body).await.0
    };
    assert_eq!(report("vic", 60_000, json!(null)).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(report("vic", 1000, json!(60_001)).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(report("vic", 1000, json!(700)).await, StatusCode::NO_CONTENT);
    assert_eq!(report("", 1000, json!(null)).await, StatusCode::NO_CONTENT, "from a guest");

    let text = metrics(&app).await;
    for line in [
        "livec_people_online 1",
        "livec_broadcasts{status=\"ready\"} 1",
        "livec_broadcasts{status=\"live\"} 0",
        "livec_playback_seconds_total{state=\"playing\"} 2.0",
        "livec_playback_seconds_total{state=\"stalled\"} 1.0",
        "livec_first_picture_seconds_bucket{le=\"1.0\"} 1",
        "livec_request_seconds_count{status=\"4xx\"} 2",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} is missing in\n{text}");
    }
}

/// Opens the chat as a guest with the fingerprint and gives the answer.
async fn follow_as_guest(app: &Arc<App>, room: Uuid, visitor: &str, ip: &str) -> axum::response::Response {
    let request = request("GET", &format!("/api/rooms/{room}/messages?visitor={visitor}"), "").header("x-real-ip", ip);
    public_router(app.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap()
}

#[sqlx::test]
async fn guests_only_watch(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let id = app.store.create_room(ann, "a", Mode::Cohost, "", None).await.unwrap();
    app.store.create_broadcast(id, None).await.unwrap();
    let room = format!("/api/rooms/{id}");

    for token in ["", "ended"] {
        let (status, body) = send(&app, "GET", &room, token, json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!((&body["room"]["can_manage"], &body["room"]["owner"]), (&json!(false), &json!(null)));
        assert!(body["playback"]["flv"].is_string());
    }
    let gone = format!("/api/rooms/{}", Uuid::new_v4());
    assert_eq!(send(&app, "GET", &gone, "", json!({})).await.0, StatusCode::NOT_FOUND);

    for (method, path) in [
        ("GET", "/api/rooms".into()),
        ("GET", format!("{room}/recordings")),
        ("POST", format!("{room}/messages")),
        ("GET", format!("{room}/stage/seat")),
        ("POST", format!("{room}/stage/seat")),
        ("GET", format!("{room}/mutes")),
        ("DELETE", room.clone()),
    ] {
        let status = send(&app, method, &path, "", json!({ "text": "a" })).await.0;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
}

#[sqlx::test]
async fn guests_follow_the_chat_and_count_by_fingerprint(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let (first, second) = ("0123456789abcdef0123456789abcdef", "f123456789abcdef0123456789abcdef");

    let mut open = vec![];
    for visitor in [first, first, second] {
        open.push(follow_as_guest(&app, id, visitor, "192.0.2.1").await);
    }
    assert!(open.iter().all(|response| response.status() == StatusCode::OK));
    let room = send(&app, "GET", &format!("/api/rooms/{id}"), "", json!({})).await.1;
    assert_eq!(room["room"]["online"], 2, "each fingerprint once");
    assert_eq!(follow_as_guest(&app, id, "x", "192.0.2.1").await.status(), StatusCode::BAD_REQUEST);

    // Equal phones have the same fingerprint, so only the network has a limit
    for _ in 3..200 {
        open.push(follow_as_guest(&app, id, first, "192.0.2.1").await);
    }
    assert!(open.iter().all(|response| response.status() == StatusCode::OK));
    assert_eq!(follow_as_guest(&app, id, second, "192.0.2.1").await.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(follow_as_guest(&app, id, first, "192.0.2.2").await.status(), StatusCode::OK);
    Follower::new(&app, &format!("/api/rooms/{id}"), "ann").await;
}

#[sqlx::test]
async fn stopping_ends_open_chats(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let id = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let mut follower = Follower::new(&app, &format!("/api/rooms/{id}"), "ann").await;
    follower.next().await;
    app.stop.cancel();
    let end = tokio::time::timeout(Duration::from_secs(5), follower.0.next()).await.unwrap();
    assert!(end.is_none());
}

/// Serves the router and sends a request over a connection of its own.
async fn connect(router: Router, method: &str, path: &str, token: &str, body: &Value) -> TcpStream {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut stream = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
    tokio::spawn(async { axum::serve(listener, router).await });
    let body = body.to_string();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nhost: livec\r\norigin: https://livec\r\ncookie: __Host-livec={token}\r\n\
         content-type: application/json\r\ncontent-length: {}\r\nx-real-ip: 192.0.2.1\r\nuser-agent: Browser\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    stream
}

/// Waits until the query gives true.
async fn until(pool: &PgPool, query: &'static str) {
    let check = async {
        while !sqlx::query_scalar::<_, bool>(query).fetch_one(pool).await.unwrap() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), check).await.unwrap();
}

/// Ends the connection before the answer and waits until the server has noticed.
async fn hang_up(mut stream: TcpStream) {
    stream.shutdown().await.unwrap();
    let mut answer = vec![];
    timeout(Duration::from_secs(5), stream.read_to_end(&mut answer)).await.unwrap().unwrap();
    assert!(answer.is_empty(), "{}", String::from_utf8_lossy(&answer));
}

async fn finish_changes(app: &App) {
    app.changes.close();
    timeout(Duration::from_secs(5), app.changes.wait()).await.unwrap();
}

const AUDIT_IS_STUCK: &str = "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE relation = 'audit_log'::regclass AND NOT granted
    AND database = (SELECT oid FROM pg_database WHERE datname = current_database()))";

#[sqlx::test]
async fn a_change_is_recorded_without_its_client(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "adm", Role::Admin).await;
    let ann = add_user(&app, "ann", Role::Viewer).await;
    let mut lock = app.store.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE audit_log IN EXCLUSIVE MODE").execute(&mut *lock).await.unwrap();

    let stream = connect(public_router(app.clone()), "PUT", &format!("/api/users/{ann}/ban"), "adm", &json!({})).await;
    until(&app.store.pool, AUDIT_IS_STUCK).await;
    hang_up(stream).await;
    lock.rollback().await.unwrap();
    finish_changes(&app).await;

    let entries = audit(&app.store, &["actor", "action", "ip", "user_agent"]).await;
    assert_eq!(entries, [json!(["adm", "user.ban", "192.0.2.1", "Browser"])]);
    assert!(audit(&app.store, &["request_id"]).await[0][0].is_string());
}

#[sqlx::test]
async fn a_change_takes_effect_without_its_client(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "adm", Role::Admin).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    app.store.set_stream_key(room, "key", None).await.unwrap();
    let broadcast = app.store.create_broadcast(room, None).await.unwrap().unwrap();
    app.store.accept_publisher(room, "c1", KEY).await.unwrap();
    app.store.picture_seen(broadcast, "c1").await.unwrap();
    assert_eq!(send(&app, "GET", "/api/me", "ann", json!({})).await.0, StatusCode::OK);
    sqlx::raw_sql(
        "CREATE FUNCTION wait() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(1); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_commit AFTER UPDATE ON users DEFERRABLE INITIALLY DEFERRED
             FOR EACH ROW EXECUTE FUNCTION wait();",
    )
    .execute(&app.store.pool)
    .await
    .unwrap();

    let stream = connect(public_router(app.clone()), "PUT", &format!("/api/users/{ann}/ban"), "adm", &json!({})).await;
    let is_committing =
        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event = 'PgSleep')";
    until(&app.store.pool, is_committing).await;
    hang_up(stream).await;
    finish_changes(&app).await;

    assert_eq!(send(&app, "GET", "/api/me", "ann", json!({})).await.0, StatusCode::UNAUTHORIZED);
    let entries = audit(&app.store, &["actor", "action"]).await;
    assert!(entries.ends_with(&[json!(["adm", "user.ban"]), json!(["adm", "broadcast.end"])]), "{entries:?}");
    let marks = app.store.messages(room).await.unwrap();
    assert_eq!(marks.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(), ["live", "ended"]);
    assert!(app.wake.notified().now_or_never().is_some());
}

#[sqlx::test]
async fn a_callback_finishes_without_the_media_server(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    app.store.set_stream_key(room, "key", None).await.unwrap();
    app.store.create_broadcast(room, None).await.unwrap().unwrap();
    let mut lock = app.store.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE audit_log IN EXCLUSIVE MODE").execute(&mut *lock).await.unwrap();

    let hook =
        json!({ "action": "on_publish", "client_id": "c1", "vhost": VHOST, "app": "live", "stream": room, "param": "?key=key" });
    let stream = connect(internal_router(app.clone()), "POST", "/hooks/srs?secret=hook", "", &hook).await;
    until(&app.store.pool, AUDIT_IS_STUCK).await;
    hang_up(stream).await;
    lock.rollback().await.unwrap();
    finish_changes(&app).await;

    let entries = audit(&app.store, &["actor", "action", "ip", "user_agent", "request_id"]).await;
    assert_eq!(entries, [json!([null, "broadcast.connect", null, null, null])]);
    assert!(app.wake.notified().now_or_never().is_some());
}

/// Everything that is stored, except for the audit log.
async fn stored(pool: &PgPool) -> Vec<Value> {
    let mut tables = vec![];
    for table in [
        "users",
        "sessions",
        "rooms",
        "room_covers",
        "broadcasts",
        "broadcast_minutes",
        "whip_credentials",
        "stage_members",
        "recordings",
        "messages",
        "mutes",
        "room_invitations",
        "blocked_words",
        "reports",
    ] {
        let rows = format!("SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)), '[]') FROM {table} t");
        tables.push(sqlx::query_scalar(AssertSqlSafe(rows)).fetch_one(pool).await.unwrap());
    }
    tables
}

/// Makes every new audit entry fail.
async fn refuse_entries(pool: &PgPool) {
    sqlx::query("ALTER TABLE audit_log ADD CONSTRAINT refuse CHECK (false) NOT VALID").execute(pool).await.unwrap();
}

async fn allow_entries(pool: &PgPool) {
    sqlx::query("ALTER TABLE audit_log DROP CONSTRAINT refuse").execute(pool).await.unwrap();
}

/// Adds a room with a live broadcast.
async fn add_live(store: &Store, owner: Uuid, mode: Mode) -> (Uuid, Uuid) {
    let room = store.create_room(owner, "room", mode, "", None).await.unwrap();
    let broadcast = store.create_broadcast(room, None).await.unwrap().unwrap();
    store.set_composite_key(broadcast, "composite").await.unwrap();
    assert!(store.accept_publisher(room, "c", PublishCredential::Composite("composite")).await.unwrap());
    assert!(store.picture_seen(broadcast, "c").await.unwrap());
    (room, broadcast)
}

#[sqlx::test]
async fn a_change_without_its_entry_does_not_happen(pool: PgPool) {
    let app = app(pool).await;
    let (store, pool) = (&app.store, &app.store.pool);
    add_user(&app, "adm", Role::Admin).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let (stage, show) = add_live(store, ann, Mode::Cohost).await;
    let empty = store.create_room(ann, "empty", Mode::Standard, "", None).await.unwrap();
    let mut live = vec![];
    for name in ["bob", "dan", "eve"] {
        let user = add_user(&app, name, Role::Streamer).await;
        live.push((user, add_live(store, user, Mode::Standard).await.0));
    }
    let [(bob, _), (dan, _), (eve, _)] = live[..] else { panic!("three users") };
    let fay = add_user(&app, "fay", Role::Streamer).await;
    let idle = store.create_room(fay, "idle", Mode::Standard, "", None).await.unwrap();
    let gus = add_user(&app, "gus", Role::Viewer).await;
    store.ban_user(gus, None).await.unwrap();
    let vic = add_user(&app, "vic", Role::Viewer).await;
    let mut seats = vec![];
    for name in ["waiting", "seated", "leaving"] {
        let user = add_user(&app, name, Role::Viewer).await;
        store.request_seat(show, user, None).await.unwrap();
        seats.push(store.seat(show, user).await.unwrap().unwrap().id);
    }
    store.accept_member(show, seats[1], None).await.unwrap();
    store.mute_user(stage, fay, None).await.unwrap();
    store.invite(empty, "fay", None).await.unwrap();
    store.set_announcement(empty, unix_ms() + 3_600_000, "", &by(ann)).await.unwrap();
    let (stage_path, empty_path) = (format!("/api/rooms/{stage}"), format!("/api/rooms/{empty}"));
    assert_eq!(
        send(&app, "POST", &format!("{stage_path}/messages"), "vic", json!({ "text": "hi" })).await.0,
        StatusCode::NO_CONTENT
    );
    let message = store.messages(stage).await.unwrap().last().unwrap().id;
    let reports = format!("{stage_path}/reports");
    assert_eq!(send(&app, "POST", &reports, "vic", json!({ "reason": "a" })).await.0, StatusCode::NO_CONTENT);
    let report: i64 = sqlx::query_scalar("SELECT id FROM reports").fetch_one(pool).await.unwrap();
    let mut notices = store.notices();
    let mut follower = Follower::new(&app, &stage_path, "ann").await;
    follower.next().await;
    while app.wake.notified().now_or_never().is_some() {}

    let new_user = json!({ "username": "new", "password": "long password", "role": "viewer" });
    let own_password = json!({ "current": "password", "new": "long password" });
    let none = json!({});
    let changes: Vec<(&str, String, &str, Value, &[&str])> = vec![
        ("POST", "/api/users".into(), "adm", new_user, &["user.create"]),
        ("PATCH", format!("/api/users/{bob}"), "adm", json!({ "role": "viewer" }), &["user.update", "broadcast.end"]),
        ("PATCH", format!("/api/users/{vic}"), "adm", json!({ "role": "streamer" }), &["user.update"]),
        ("PUT", format!("/api/users/{dan}/ban"), "adm", none.clone(), &["user.ban", "broadcast.end"]),
        ("DELETE", format!("/api/users/{gus}/ban"), "adm", none.clone(), &["user.unban"]),
        ("DELETE", format!("/api/users/{eve}"), "adm", none.clone(), &["user.delete", "broadcast.end"]),
        ("PUT", "/api/me/password".into(), "fay", own_password, &["user.change_password"]),
        ("POST", "/api/session".into(), "", json!({ "username": "vic", "password": "password" }), &["session.create"]),
        ("POST", "/api/rooms".into(), "ann", json!({ "name": "a", "mode": "standard" }), &["room.create"]),
        ("PATCH", empty_path.clone(), "ann", json!({ "name": "b" }), &["room.update"]),
        ("PATCH", empty_path.clone(), "ann", json!({ "access": "password", "password": "secret" }), &["room.update"]),
        ("POST", format!("{empty_path}/invitations"), "ann", json!({ "username": "vic" }), &["room.invite"]),
        ("DELETE", format!("{empty_path}/invitations/{fay}"), "ann", none.clone(), &["room.uninvite"]),
        ("POST", format!("{empty_path}/stream-key"), "ann", none.clone(), &["room.reset_key"]),
        ("PUT", format!("{empty_path}/announcement"), "ann", json!({ "at_ms": unix_ms() + 3_600_000 }), &["room.announce"]),
        ("DELETE", format!("{empty_path}/announcement"), "ann", none.clone(), &["room.unannounce"]),
        ("DELETE", empty_path, "ann", none.clone(), &["room.delete"]),
        ("POST", format!("/api/rooms/{idle}/broadcast"), "fay", none.clone(), &["broadcast.start"]),
        ("POST", format!("{stage_path}/stage/seat"), "vic", none.clone(), &["stage.request"]),
        ("POST", format!("{stage_path}/stage/members/{}/accept", seats[0]), "ann", none.clone(), &["stage.accept"]),
        ("DELETE", format!("{stage_path}/stage/members/{}", seats[1]), "ann", none.clone(), &["stage.dismiss"]),
        ("DELETE", format!("{stage_path}/stage/seat"), "leaving", none.clone(), &["stage.leave"]),
        ("PUT", format!("{stage_path}/mutes/{vic}"), "ann", none.clone(), &["chat.mute"]),
        ("DELETE", format!("{stage_path}/mutes/{fay}"), "ann", none.clone(), &["chat.unmute"]),
        ("POST", reports, "vic", json!({ "message": message, "reason": "b" }), &["report.create"]),
        ("POST", format!("/api/reports/{report}/settle"), "adm", json!({ "outcome": "acted" }), &["report.settle"]),
        ("PUT", "/api/blocked-words".into(), "adm", json!({ "words": ["bad"] }), &["word.update"]),
        ("DELETE", format!("{stage_path}/messages/{message}"), "ann", none.clone(), &["chat.delete_message"]),
        ("DELETE", format!("{stage_path}/broadcast"), "ann", none.clone(), &["broadcast.end"]),
        ("DELETE", "/api/session".into(), "vic", none.clone(), &["session.delete"]),
    ];

    let shown = async || send(&app, "GET", "/api/rooms", "adm", json!({})).await;
    let (before, shown_before) = (stored(pool).await, shown().await);
    refuse_entries(pool).await;
    let mut wrong = vec![];
    for (method, path, token, body, actions) in &changes {
        let state = stored(pool).await;
        let status = send(&app, method, path, token, body.clone()).await.0;
        let is_kept = stored(pool).await == state;
        if status != StatusCode::INTERNAL_SERVER_ERROR || !is_kept {
            wrong.push(format!("{}: {status}, unchanged: {is_kept}", actions[0]));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(stored(pool).await, before);
    assert_eq!(shown().await, shown_before);
    for token in ["ann", "bob", "dan", "eve", "fay", "vic"] {
        assert_eq!(send(&app, "GET", "/api/me", token, json!({})).await.0, StatusCode::OK, "{token}");
    }
    assert!(follower.0.next().now_or_never().is_none(), "nobody hears of it");
    assert!(notices.try_recv().is_err());
    assert!(app.wake.notified().now_or_never().is_none());
    let renamed = send(&app, "PATCH", &format!("/api/rooms/{idle}"), "fay", json!({ "description": "bad" })).await.0;
    assert_eq!(renamed, StatusCode::INTERNAL_SERVER_ERROR, "the word is not blocked");

    allow_entries(pool).await;
    assert!(sign_in(&app, "fay", "password").await.is_ok(), "the old password");
    let (_, mut count) = store.audit_log(1, None, None).await.unwrap();
    for (method, path, token, body, actions) in &changes {
        let status = send(&app, method, path, token, body.clone()).await.0;
        assert!(status.is_success(), "{method} {path}: {status}");
        let entries = audit(store, &["action"]).await;
        let expected: Vec<_> = actions.iter().map(|action| json!([action])).collect();
        assert!(entries.ends_with(&expected), "{method} {path}: {entries:?}");
        count += i64::try_from(actions.len()).unwrap();
        assert_eq!(store.audit_log(1, None, None).await.unwrap().1, count, "{method} {path}");
    }
    assert_eq!(send(&app, "GET", "/api/me", "fay", json!({})).await.0, StatusCode::OK, "the session goes on");
    for token in ["dan", "eve", "vic"] {
        assert_eq!(send(&app, "GET", "/api/me", token, json!({})).await.0, StatusCode::UNAUTHORIZED, "{token}");
    }
}

#[sqlx::test]
async fn the_service_changes_nothing_without_an_entry(pool: PgPool) {
    let app = app(pool).await;
    let (store, pool) = (&app.store, &app.store.pool);
    let mut owners = vec![];
    for number in 0..8 {
        owners.push(add_user(&app, &format!("owner{number}"), Role::Streamer).await);
    }
    let new = store.create_room(owners[0], "new", Mode::Standard, "", None).await.unwrap();
    store.set_stream_key(new, "key", None).await.unwrap();
    store.create_broadcast(new, None).await.unwrap();
    assert!(store.issue_whip(new, "token").await.unwrap());
    let shown = store.create_room(owners[1], "shown", Mode::Standard, "", None).await.unwrap();
    store.set_stream_key(shown, "key", None).await.unwrap();
    let picture = store.create_broadcast(shown, None).await.unwrap().unwrap();
    assert!(store.accept_publisher(shown, "c", KEY).await.unwrap());
    let (lost, _) = add_live(store, owners[2], Mode::Standard).await;
    let (_, left) = add_live(store, owners[3], Mode::Cohost).await;
    let (_, late) = add_live(store, owners[4], Mode::Cohost).await;
    store.host_lost(late).await.unwrap();
    sqlx::query("UPDATE broadcasts SET interrupted_at = now() - interval '1 minute' WHERE id = $1")
        .bind(late)
        .execute(pool)
        .await
        .unwrap();
    let (_, stage) = add_live(store, owners[5], Mode::Cohost).await;
    store.request_seat(stage, owners[0], None).await.unwrap();
    let guest = store.seat(stage, owners[0]).await.unwrap().unwrap().id;
    store.accept_member(stage, guest, None).await.unwrap();
    sqlx::query("UPDATE stage_members SET seen_at = now() - interval '2 minutes'").execute(pool).await.unwrap();
    for owner in &owners[6..] {
        let (room, _) = add_live(store, *owner, Mode::Standard).await;
        store.end_broadcast(room, &by(*owner)).await.unwrap();
    }
    let ended = store.unrecorded_broadcasts().await.unwrap();
    let [good, bad] = &ended[..] else { panic!("two broadcasts") };
    let replay = ExpiredRecording { id: good.id, room_id: good.room_id, is_room_deleted: false };
    let is_done = |result: Result<bool, sqlx::Error>| result.ok();
    let steps = async || {
        [
            ("software", is_done(store.accept_publisher(new, "c1", KEY).await)),
            ("browser", is_done(store.accept_publisher(new, "c2", PublishCredential::Whip("token")).await)),
            ("picture", is_done(store.picture_seen(picture, "c").await)),
            ("disconnect", is_done(store.publisher_lost(lost, "c").await)),
            ("host", is_done(store.host_lost(left).await)),
            ("expired", is_done(store.end_expired(true).await.map(|ended| ended.len() == 1))),
            ("absent", is_done(store.update_seats(&[stage], &[], false).await.map(|seated| seated.is_empty()))),
            ("replay", is_done(store.save_recording(good, Some(1000), 0).await.map(|()| true))),
            ("no replay", is_done(store.save_recording(bad, None, 0).await.map(|()| true))),
        ]
    };

    let before = stored(pool).await;
    let shown_before: Vec<_> = store.rooms(99, |_| true).iter().map(|room| (room.id, room.status)).collect();
    refuse_entries(pool).await;
    let refused = steps().await;
    assert!(refused.iter().all(|(_, done)| done.is_none()), "{refused:?}");
    assert_eq!(stored(pool).await, before);
    let shown: Vec<_> = store.rooms(99, |_| true).iter().map(|room| (room.id, room.status)).collect();
    assert_eq!(shown, shown_before);

    allow_entries(pool).await;
    let (_, count) = store.audit_log(1, None, None).await.unwrap();
    let done = steps().await;
    assert!(done.iter().all(|(_, done)| *done == Some(true)), "{done:?}");
    let before = stored(pool).await;
    refuse_entries(pool).await;
    assert!(store.recording_deleted(&replay).await.is_err());
    assert_eq!(stored(pool).await, before);
    allow_entries(pool).await;
    store.recording_deleted(&replay).await.unwrap();

    let expected = [
        "broadcast.connect",
        "broadcast.connect",
        "broadcast.live",
        "broadcast.interrupt",
        "broadcast.interrupt",
        "broadcast.end",
        "stage.leave",
        "replay.ready",
        "replay.fail",
        "replay.delete",
    ];
    assert!(audit(store, &["actor", "action"]).await.ends_with(&expected.map(|action| json!([null, action]))));
    assert_eq!(store.audit_log(1, None, None).await.unwrap().1, count + 10);
}

#[sqlx::test]
async fn what_changes_nothing_works_without_entries(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = app.store.create_room(ann, "a", Mode::Cohost, "", None).await.unwrap();
    app.store.create_broadcast(room, None).await.unwrap();
    refuse_entries(&app.store.pool).await;
    for (username, password) in [("ann", "wrong"), ("nobody", "password")] {
        let login = json!({ "username": username, "password": password });
        let answer = send(&app, "POST", "/api/session", "", login).await;
        assert_eq!(answer, (StatusCode::UNAUTHORIZED, json!({ "error": "wrong_login" })));
    }
    let change = json!({ "current": "wrong", "new": "long password" });
    assert_eq!(send(&app, "PUT", "/api/me/password", "ann", change).await.1, json!({ "error": "wrong_password" }));
    let join = format!("/api/rooms/{room}/stage");
    assert_eq!(send(&app, "POST", &join, "ann", json!({})).await.0, StatusCode::OK);
}

#[sqlx::test]
async fn changes_of_a_room_are_compared_with_what_is_stored(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = app.store.create_room(ann, "old", Mode::Standard, "", None).await.unwrap();
    // The memory does not know this yet
    sqlx::query("UPDATE rooms SET name = 'stored'").execute(&app.store.pool).await.unwrap();
    for name in ["stored", "new"] {
        let status = send(&app, "PATCH", &format!("/api/rooms/{room}"), "ann", json!({ "name": name })).await.0;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let entries = audit(&app.store, &["action", "detail"]).await;
    assert_eq!(entries, [json!(["room.update", { "changes": { "name": ["stored", "new"] } }])]);
}

#[sqlx::test]
async fn asking_for_a_seat_twice_at_once_makes_one_request(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let room = app.store.create_room(ann, "a", Mode::Cohost, "", None).await.unwrap();
    app.store.create_broadcast(room, None).await.unwrap();
    let seat = format!("/api/rooms/{room}/stage/seat");
    let ask = || send(&app, "POST", &seat, "vic", json!({}));
    let mut lock = app.store.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE audit_log IN EXCLUSIVE MODE").execute(&mut *lock).await.unwrap();
    let release = async {
        until(&app.store.pool, AUDIT_IS_STUCK).await;
        // Both have arrived by now
        sleep(Duration::from_millis(200)).await;
        lock.rollback().await.unwrap();
    };
    let (first, second, ()) = tokio::join!(ask(), ask(), release);
    assert_eq!([first.0, second.0], [StatusCode::NO_CONTENT; 2]);
    assert_eq!(audit(&app.store, &["actor", "action"]).await, [json!(["vic", "stage.request"])]);
}

#[sqlx::test]
async fn concurrent_changes_are_seen_by_their_callers(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let changes = (0..20).map(async |number| {
        let room = app.store.create_room(ann, "room", Mode::Standard, "", None).await.unwrap();
        let path = format!("/api/rooms/{room}");
        for round in 0..5 {
            let name = format!("{number}-{round}");
            assert_eq!(send(&app, "PATCH", &path, "ann", json!({ "name": name })).await.0, StatusCode::NO_CONTENT);
            assert_eq!(send(&app, "GET", &path, "ann", json!({})).await.1["room"]["name"], name);
        }
        assert_eq!(send(&app, "DELETE", &path, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(send(&app, "GET", &path, "ann", json!({})).await.0, StatusCode::NOT_FOUND);
    });
    futures_util::future::join_all(changes).await;
}

#[sqlx::test]
async fn replays_are_listed_without_reading_the_rooms_again(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let store = &app.store;
    let room = store.create_room(ann, "room", Mode::Standard, "", None).await.unwrap();
    store.set_stream_key(room, "key", None).await.unwrap();
    // One replay each: deleted, failed, ready, in preparation, and one in another room
    let mut ids = vec![];
    for _ in 0..4 {
        let id = store.create_broadcast(room, None).await.unwrap().unwrap();
        assert!(store.accept_publisher(room, "c", KEY).await.unwrap());
        assert!(store.picture_seen(id, "c").await.unwrap());
        store.end_broadcast(room, &by(ann)).await.unwrap();
        ids.push(id);
    }
    let (other, _) = add_live(store, ann, Mode::Cohost).await;
    store.end_broadcast(other, &by(ann)).await.unwrap();
    for (seconds, id) in (1..).zip(&ids) {
        let query = sqlx::query("UPDATE broadcasts SET live_at = to_timestamp($2) WHERE id = $1");
        query.bind(id).bind(f64::from(seconds)).execute(&store.pool).await.unwrap();
    }

    let count =
        async || metrics(&app).await.lines().find(|line| line.starts_with("livec_refresh_seconds_count")).map(String::from);
    let before = count().await;
    assert!(before.is_some());
    let unrecorded = store.unrecorded_broadcasts().await.unwrap();
    for (id, duration) in ids.iter().zip([Some(1000), None, Some(3000)]) {
        store.save_recording(unrecorded.iter().find(|b| b.id == *id).unwrap(), duration, 0).await.unwrap();
    }
    store.recording_deleted(&ExpiredRecording { id: ids[0], room_id: room, is_room_deleted: false }).await.unwrap();
    assert_eq!(count().await, before);

    let (status, mut replays) = send(&app, "GET", &format!("/api/rooms/{room}/recordings"), "ann", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let url = replays[1]["url"].take();
    assert!(url.as_str().unwrap().contains(&ids[2].to_string()), "{url}");
    let expected = json!([
        { "id": ids[3], "started_ms": 4000, "duration_ms": null, "url": null, "clips": [] },
        { "id": ids[2], "started_ms": 3000, "duration_ms": 3000, "url": null, "clips": [] },
    ]);
    assert_eq!(replays, expected);
}

/// Gets the replays of a room as `vic`, who has to exist.
async fn replays(app: &Arc<App>, room: Uuid) -> (StatusCode, Value) {
    send(app, "GET", &format!("/api/rooms/{room}/recordings"), "vic", json!({})).await
}

/// Hides every replay without the store knowing it.
async fn hide_replays(pool: &PgPool) {
    sqlx::query("UPDATE broadcasts SET live_at = NULL").execute(pool).await.unwrap();
}

#[sqlx::test]
async fn replays_are_read_once(pool: PgPool) {
    let app = app(pool).await;
    add_user(&app, "vic", Role::Viewer).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let (room, broadcast) = add_live(&app.store, ann, Mode::Standard).await;
    app.store.end_broadcast(room, &by(ann)).await.unwrap();

    let first = replays(&app, room).await;
    assert_eq!(first.1[0]["id"], json!(broadcast));
    hide_replays(&app.store.pool).await;
    app.store.refresh().await.unwrap();
    assert_eq!(replays(&app, room).await, first);
}

#[sqlx::test]
async fn every_change_of_the_replays_is_seen(pool: PgPool) {
    let app = app(pool).await;
    let store = &app.store;
    add_user(&app, "vic", Role::Viewer).await;
    let admin = User { id: add_user(&app, "adm", Role::Admin).await, username: "adm".into(), role: Role::Admin };
    let durations = async |room: Uuid| {
        let (status, list) = replays(&app, room).await;
        assert_eq!(status, StatusCode::OK);
        list.as_array().unwrap().iter().map(|replay| replay["duration_ms"].as_i64()).collect::<Vec<_>>()
    };

    let mut rooms = vec![];
    for end in ["owner", "admin", "expiry", "ban", "deletion", "demotion"] {
        let user = add_user(&app, end, Role::Streamer).await;
        let (room, _) = add_live(store, user, Mode::Standard).await;
        assert_eq!(durations(room).await, [], "{end}");
        match end {
            "owner" => assert!(store.end_broadcast(room, &by(user)).await.unwrap().is_some()),
            "admin" => assert!(store.end_broadcast(room, &admin).await.unwrap().is_some()),
            "expiry" => {
                assert!(store.publisher_lost(room, "c").await.unwrap());
                let query = sqlx::query("UPDATE broadcasts SET interrupted_at = now() - interval '31 s' WHERE room_id = $1");
                query.bind(room).execute(&store.pool).await.unwrap();
                assert_eq!(store.end_expired(true).await.unwrap().len(), 1);
            }
            "ban" => assert!(store.ban_user(user, None).await.unwrap()),
            "deletion" => assert!(store.delete_user(user, None).await.unwrap()),
            _ => assert_eq!(store.update_user(user, Some(Role::Viewer), None, None).await.unwrap().unwrap().len(), 1),
        }
        assert_eq!(durations(room).await, [None], "{end}");
        rooms.push(room);
    }

    let unrecorded = store.unrecorded_broadcasts().await.unwrap();
    for (room, duration, expected) in [(rooms[0], Some(1000), vec![Some(1000)]), (rooms[1], None, vec![])] {
        let broadcast = unrecorded.iter().find(|b| b.room_id == room).unwrap();
        store.save_recording(broadcast, duration, 0).await.unwrap();
        assert_eq!(durations(room).await, expected);
        store.recording_deleted(&ExpiredRecording { id: broadcast.id, room_id: room, is_room_deleted: false }).await.unwrap();
        assert_eq!(durations(room).await, []);
    }
    assert_eq!(store.delete_room(rooms[2], None).await.unwrap(), Changed::Yes);
    assert_eq!(replays(&app, rooms[2]).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn a_failed_commit_may_have_changed_the_replays(pool: PgPool) {
    let app = app(pool).await;
    let store = &app.store;
    add_user(&app, "vic", Role::Viewer).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let (room, _) = add_live(store, ann, Mode::Standard).await;
    store.end_broadcast(room, &by(ann)).await.unwrap();
    let unrecorded = store.unrecorded_broadcasts().await.unwrap();
    assert_eq!(replays(&app, room).await.1.as_array().unwrap().len(), 1);

    // Every commit with an audit entry fails
    for query in [
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$",
        "CREATE CONSTRAINT TRIGGER refuse AFTER INSERT ON audit_log DEFERRABLE INITIALLY DEFERRED
         FOR EACH ROW EXECUTE FUNCTION refuse()",
    ] {
        sqlx::query(query).execute(&store.pool).await.unwrap();
    }
    hide_replays(&store.pool).await;
    assert!(store.save_recording(&unrecorded[0], Some(1000), 0).await.is_err());
    assert_eq!(replays(&app, room).await.1, json!([]));
}

const BOT: &str = "1:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Stands in for Telegram, which knows one bot and one chat, and for webhooks. Keeps the key and body of each request.
async fn receiver() -> (String, Arc<Mutex<Vec<(String, Value)>>>) {
    let received = Arc::new(Mutex::new(vec![]));
    let keep = received.clone();
    let hook = |headers: HeaderMap, Json(body): Json<Value>| async move {
        let key = headers.get("authorization").map_or("", |key| key.to_str().unwrap()).to_owned();
        keep.lock().unwrap().push((key, body));
    };
    let telegram = |Path(bot): Path<String>, Json(message): Json<Value>| async move {
        match (bot == format!("bot{BOT}"), message["chat_id"] == -42) {
            (true, true) => StatusCode::OK,
            (true, false) => StatusCode::BAD_REQUEST,
            (false, _) => StatusCode::UNAUTHORIZED,
        }
    };
    let router = Router::new()
        .route("/hook", post(hook))
        .route("/moved", post(async || Redirect::temporary("/hook")))
        .route("/{bot}/sendMessage", post(telegram));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async { axum::serve(listener, router).await });
    (url, received)
}

#[sqlx::test]
async fn admins_manage_notification_channels(pool: PgPool) {
    let (url, received) = receiver().await;
    let directory = TempDir::new().unwrap();
    let app = app_with(pool, directory.path(), &url).await;
    add_user(&app, "adm", Role::Admin).await;
    let base = "/api/notifications/channels";
    let call = async |method: &str, path: &str, body: Value| send(&app, method, path, "adm", body).await;
    let hook = format!("{url}/hook");

    for (body, expected) in [
        (json!({ "kind": "webhook", "target": hook, "events": [] }), "no_events"),
        (json!({ "kind": "webhook", "target": "example.com" }), "invalid_url"),
        (json!({ "kind": "webhook", "target": "http://169.254.169.254/" }), "invalid_url"),
        (json!({ "kind": "webhook", "target": hook, "secret": "a\nb" }), "invalid_key"),
        (json!({ "kind": "telegram", "target": "7" }), "invalid_token"),
        (json!({ "kind": "telegram", "target": "7", "secret": "1:short" }), "invalid_token"),
        (json!({ "kind": "telegram", "target": "7", "secret": format!("{BOT}/../x") }), "invalid_token"),
        (json!({ "kind": "telegram", "target": "0", "secret": BOT }), "invalid_chat"),
        (json!({ "kind": "telegram", "target": "@group", "secret": BOT }), "invalid_chat"),
    ] {
        let mut new = json!({ "events": ["alert.firing"], "is_active": true });
        new.as_object_mut().unwrap().extend(body.as_object().unwrap().clone());
        assert_eq!(
            call("POST", base, new.clone()).await,
            (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": expected })),
            "{new}"
        );
    }

    let mut ids = vec![];
    for (kind, target, secret) in
        [("webhook", hook.as_str(), json!("key")), ("telegram", "7", json!(BOT)), ("browser", "", json!(null))]
    {
        let new = json!({ "kind": kind, "target": target, "secret": secret, "events": ["alert.firing"], "is_active": true });
        let (status, body) = call("POST", base, new).await;
        assert_eq!(status, StatusCode::CREATED);
        ids.push(format!("{base}/{}", body["id"].as_str().unwrap()));
    }
    let [webhook, telegram, browser] = &ids[..] else { panic!("three channels") };
    let list = call("GET", base, json!({})).await.1;
    let shown: Vec<Value> = list.as_array().unwrap().iter().map(|c| json!([c["kind"], c["target"], c["has_secret"]])).collect();
    assert_eq!(json!(shown), json!([["webhook", hook, true], ["telegram", "7", true], ["browser", "", false]]));
    assert!(!list.to_string().contains(BOT) && !list.to_string().contains("\"key\""));

    // Alertmanager gets the secrets in a file that nobody else reads
    let file = directory.path().join("alertmanager.json");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let direct = || {
        let configuration: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        configuration["receivers"][1].clone()
    };
    assert_eq!(direct()["telegram_configs"][0]["bot_token"], BOT);
    assert_eq!(direct()["webhook_configs"][0]["url"], json!(hook));

    // A test gives the real result
    let test = async |channel: &str| {
        let (status, body) = call("POST", &format!("{channel}/test"), json!({})).await;
        assert_eq!(status, StatusCode::OK);
        json!([body["status_code"], body["error"]])
    };
    let change = async |channel: &str, body: Value| assert_eq!(call("PATCH", channel, body).await.0, StatusCode::NO_CONTENT);
    assert_eq!(test(webhook).await, json!([200, null]));
    let (key, body) = received.lock().unwrap().pop().unwrap();
    assert_eq!((key.as_str(), &body["event"], &body["room"]), ("Bearer key", &json!("test"), &json!(null)));
    // The key does not follow to another address
    let moved = json!({ "target": format!("{url}/moved") });
    assert_eq!(call("PATCH", webhook, moved).await.1, json!({ "error": "key_required" }));
    change(webhook, json!({ "target": hook })).await;
    change(webhook, json!({ "secret": "", "is_active": false })).await;
    assert_eq!(test(webhook).await, json!([200, null]));
    assert_eq!(received.lock().unwrap().pop().unwrap().0, "");
    assert_eq!(direct()["webhook_configs"], json!([]));
    change(webhook, json!({ "target": format!("{url}/moved") })).await;
    assert_eq!(test(webhook).await, json!([307, "refused"]));
    change(webhook, json!({ "target": "http://127.0.0.1:9/" })).await;
    assert_eq!(test(webhook).await, json!([null, "unreachable"]));
    assert!(received.lock().unwrap().is_empty());

    assert_eq!(test(telegram).await, json!([400, "telegram_chat"]));
    change(telegram, json!({ "target": "-42" })).await;
    assert_eq!(test(telegram).await, json!([200, null]));
    change(telegram, json!({ "secret": BOT.replace('a', "b") })).await;
    assert_eq!(test(telegram).await, json!([401, "telegram_token"]));
    assert_eq!(test(browser).await, json!([null, "no_browser"]));

    assert_eq!(call("DELETE", telegram, json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call("DELETE", telegram, json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call("PATCH", telegram, json!({})).await.1, json!({ "error": "channel_not_found" }));
    assert_eq!(direct()["telegram_configs"], json!([]));
    // Deliveries stay after the channel is gone
    let deliveries = call("GET", "/api/notifications/deliveries", json!({})).await.1;
    assert_eq!((&deliveries["total"], &deliveries["page_size"]), (&json!(8), &json!(20)));
    let results: Vec<Value> = deliveries["items"]
        .as_array()
        .unwrap()
        .iter()
        .take(4)
        .map(|d| json!([d["kind"], d["target"], d["event"], d["error"]]))
        .collect();
    let expected = json!([
        ["browser", "", "test", "no_browser"],
        ["telegram", "-42", "test", "telegram_token"],
        ["telegram", "-42", "test", null],
        ["telegram", "7", "test", "telegram_chat"],
    ]);
    assert_eq!(json!(results), expected);
    assert_eq!(deliveries["items"][0]["text"], "收到这条消息，说明通知可以送达。");
    let second = call("GET", "/api/notifications/deliveries?page=2", json!({})).await.1;
    assert_eq!(second["items"], json!([]));
    let entries = audit(&app.store, &["action", "detail"]).await;
    assert_eq!(entries.last(), Some(&json!(["notification.delete", { "channel": "telegram" }])));
    let entries = json!(entries).to_string();
    assert!(!entries.contains("http") && !entries.contains("aaaa"));
}

#[sqlx::test]
async fn channels_get_the_events_they_want(pool: PgPool) {
    let (url, received) = receiver().await;
    let directory = TempDir::new().unwrap();
    let app = app_with(pool, directory.path(), &url).await;
    let store = &app.store;
    add_user(&app, "adm", Role::Admin).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let running = tokio::spawn({
        let app = app.clone();
        async move { notification::run(&app).await }
    });
    let all = [
        "alert.firing",
        "alert.resolved",
        "broadcast.live",
        "broadcast.interrupt",
        "broadcast.resume",
        "broadcast.end",
        "replay.ready",
        "replay.fail",
        "report.create",
    ];
    for (kind, key, events, is_active) in [
        ("webhook", "all", &all[..], true),
        ("webhook", "end", &["broadcast.end"], true),
        ("webhook", "off", &all[..], false),
        ("browser", "", &["broadcast.live"], true),
    ] {
        let target = format!("{url}/hook");
        let new = json!({ "kind": kind, "target": target, "secret": key, "events": events, "is_active": is_active });
        assert_eq!(send(&app, "POST", "/api/notifications/channels", "adm", new).await.0, StatusCode::CREATED);
    }
    // The answer for the others would not end, so this is not in the list of `roles_limit_what_users_can_do`
    add_user(&app, "vic", Role::Viewer).await;
    let refused = send(&app, "GET", "/api/notifications/events", "vic", json!({})).await.0;
    assert_eq!(refused, StatusCode::FORBIDDEN);
    let follow = request("GET", "/api/notifications/events", "adm").body(Body::empty()).unwrap();
    let mut browser = public_router(app.clone()).oneshot(follow).await.unwrap().into_body().into_data_stream();

    // A whole broadcast, whose end is late enough for a length
    let (room, broadcast) = add_live(store, ann, Mode::Cohost).await;
    assert!(store.host_lost(broadcast).await.unwrap());
    let key = PublishCredential::Composite("composite");
    assert!(store.accept_publisher(room, "d", key).await.unwrap());
    assert!(store.picture_seen(broadcast, "d").await.unwrap());
    store.end_broadcast(room, &by(ann)).await.unwrap();
    let unrecorded = store.unrecorded_broadcasts().await.unwrap();
    store.save_recording(&unrecorded[0], Some(3_720_000), 2).await.unwrap();
    // Nobody saw this one
    let empty = store.create_room(ann, "empty", Mode::Standard, "", None).await.unwrap();
    store.create_broadcast(empty, None).await.unwrap().unwrap();
    store.end_broadcast(empty, &by(ann)).await.unwrap();
    // Alertmanager can send both kinds at once
    let alert = |status, summary| json!({ "status": status, "annotations": { "summary": summary } });
    let alerts = json!({ "alerts": [alert("firing", "a"), alert("resolved", "b"), alert("firing", "c")] });
    for (secret, expected) in [("no", StatusCode::FORBIDDEN), ("hook", StatusCode::NO_CONTENT)] {
        let request = Request::post(format!("/hooks/alerts?secret={secret}")).header("content-type", "application/json");
        let request = request.body(Body::from(alerts.to_string())).unwrap();
        assert_eq!(internal_router(app.clone()).oneshot(request).await.unwrap().status(), expected);
    }

    until(&store.pool, "SELECT count(*) = 9 FROM notification_deliveries").await;
    let got = |key: &str| -> Vec<Value> {
        let received = received.lock().unwrap();
        let bodies = received.iter().filter(|(k, _)| k == &format!("Bearer {key}")).map(|(_, body)| body);
        bodies.map(|body| json!([body["event"], body["text"], body["room"]["name"]])).collect()
    };
    let end = json!(["broadcast.end", "room，主播结束，时长 不到 1 分钟", "room"]);
    let expected = json!([
        ["broadcast.live", "room", "room"],
        ["broadcast.interrupt", "room", "room"],
        ["broadcast.resume", "room", "room"],
        end,
        ["replay.ready", "room，时长 1 小时 2 分，缺少片段 2 个", "room"],
        ["alert.firing", "a\nc", null],
        ["alert.resolved", "b", null],
    ]);
    assert_eq!(json!(got("all")), expected);
    assert_eq!(got("end"), [end]);
    assert!(got("off").is_empty());
    let line = String::from_utf8(browser.next().await.unwrap().unwrap().to_vec()).unwrap();
    let shown: Value = serde_json::from_str(line.trim().strip_prefix("data: ").unwrap()).unwrap();
    assert_eq!((&shown["event"], &shown["room"]["id"]), (&json!("broadcast.live"), &json!(room)));

    app.stop.cancel();
    timeout(Duration::from_secs(1), running).await.unwrap().unwrap();
    assert!(timeout(Duration::from_secs(1), browser.next()).await.unwrap().is_none());
}
