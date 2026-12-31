//! Covers of rooms, and pictures of live broadcasts with a fake FFmpeg.

use std::{fs, io::Cursor, path::Path as FilePath};

use axum::response::Response;
use image::{ImageFormat, RgbImage};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tokio::task::JoinHandle;

use super::{
    access::{change, enter, invite},
    *,
};

const FAKE_FFMPEG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-camera.sh");
/// What the service takes off the longest age for the 2 s of a segment and for old files.
const TAKEN_OFF: Duration = Duration::from_secs(19);

fn png() -> Vec<u8> {
    let mut data = Cursor::new(vec![]);
    RgbImage::new(16, 16).write_to(&mut data, ImageFormat::Png).unwrap();
    data.into_inner()
}

/// Asks for something of a room; `known` is the version that the browser has.
async fn ask(app: &Arc<App>, method: &str, room: Uuid, cookies: &str, known: &str, data: Vec<u8>) -> Response {
    let request = request(method, &format!("/api/rooms/{room}/cover?v=0"), "").header("cookie", cookies);
    let request = request.header("if-none-match", known).body(Body::from(data)).unwrap();
    public_router(app.clone()).oneshot(request).await.unwrap()
}

/// Sends a picture and gives the status and the code of an error.
async fn put(app: &Arc<App>, room: Uuid, token: &str, data: Vec<u8>) -> (StatusCode, Value) {
    let response = ask(app, "PUT", room, &session(token), "", data).await;
    let (status, bytes) = (response.status(), to_bytes(response.into_body(), 1000).await.unwrap());
    (status, serde_json::from_slice::<Value>(&bytes).unwrap_or_default()["error"].take())
}

async fn get(app: &Arc<App>, room: Uuid, cookies: &str) -> StatusCode {
    ask(app, "GET", room, cookies, "", vec![]).await.status()
}

fn session(token: &str) -> String {
    format!("__Host-livec={token}")
}

/// The address of the cover in the list, if the room is there at all.
async fn listed(app: &Arc<App>, room: Uuid, cookies: &str) -> Option<Value> {
    let request = request("GET", "/api/rooms", "").header("cookie", cookies).body(Body::empty()).unwrap();
    let response = public_router(app.clone()).oneshot(request).await.unwrap();
    let rooms: Vec<Value> = serde_json::from_slice(&to_bytes(response.into_body(), 100_000).await.unwrap()).unwrap();
    rooms.into_iter().find(|listed| listed["id"] == json!(room)).map(|mut listed| listed["cover"].take())
}

async fn detail(app: &Arc<App>, room: Uuid) -> Value {
    send(app, "GET", &format!("/api/rooms/{room}"), "", json!({})).await.1["room"]["cover"].take()
}

/// Whether the details offer to remove the cover.
async fn has_cover(app: &Arc<App>, room: Uuid, token: &str) -> Value {
    send(app, "GET", &format!("/api/rooms/{room}"), token, json!({})).await.1["room"]["has_cover"].take()
}

/// The streamers `ann` and `bob`, the admin `adm`, the viewer `vic`, and a room of `ann`.
async fn site(pool: PgPool) -> (Arc<App>, Uuid) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    for (name, role) in [("bob", Role::Streamer), ("adm", Role::Admin), ("vic", Role::Viewer)] {
        add_user(&app, name, role).await;
    }
    let room = app.store.create_room(ann, "room", Mode::Standard, "", None).await.unwrap();
    (app, room)
}

#[sqlx::test]
async fn hosts_choose_the_cover(pool: PgPool) {
    let (app, room) = site(pool).await;
    assert_eq!((get(&app, room, "").await, detail(&app, room).await), (StatusCode::NOT_FOUND, Value::Null));
    for (token, status) in [("", StatusCode::UNAUTHORIZED), ("vic", StatusCode::FORBIDDEN), ("bob", StatusCode::FORBIDDEN)] {
        assert_eq!(put(&app, room, token, png()).await.0, status, "{token}");
        assert_eq!(ask(&app, "DELETE", room, &session(token), "", vec![]).await.status(), status, "{token}");
    }
    assert_eq!(put(&app, Uuid::new_v4(), "ann", png()).await.0, StatusCode::NOT_FOUND);

    let mut addresses = vec![];
    for token in ["ann", "adm"] {
        assert_eq!(put(&app, room, token, png()).await.0, StatusCode::NO_CONTENT);
        addresses.push(detail(&app, room).await);
        assert_eq!(listed(&app, room, &session("vic")).await.as_ref(), addresses.last());
    }
    for (token, expected) in [("", false), ("vic", false), ("bob", false), ("ann", true), ("adm", true)] {
        assert_eq!(has_cover(&app, room, token).await, json!(expected), "{token}");
    }
    assert_ne!(addresses[0], addresses[1], "another address for another picture");
    let version = addresses[1].as_str().unwrap().strip_prefix(&format!("/api/rooms/{room}/cover?v=")).unwrap();
    let response = ask(&app, "GET", room, "", "", vec![]).await;
    let header = |name: &str| response.headers()[name].to_str().unwrap().to_owned();
    assert_eq!(header("content-type"), "image/jpeg");
    assert_eq!(header("x-content-type-options"), "nosniff");
    assert_eq!(header("cache-control"), "private, no-cache");
    assert_eq!(header("etag"), format!("\"{version}\""));
    let jpeg = to_bytes(response.into_body(), 100_000).await.unwrap();
    assert_eq!(image::guess_format(&jpeg).unwrap(), ImageFormat::Jpeg);

    for _ in 0..2 {
        assert_eq!(ask(&app, "DELETE", room, &session("ann"), "", vec![]).await.status(), StatusCode::NO_CONTENT);
    }
    assert_eq!((get(&app, room, "").await, detail(&app, room).await), (StatusCode::NOT_FOUND, Value::Null));
    assert_eq!(has_cover(&app, room, "ann").await, json!(false));
    let expected = [("ann", "room.cover"), ("adm", "room.cover"), ("ann", "room.uncover")];
    assert_eq!(audit(&app.store, &["actor", "action"]).await, expected.map(|(actor, action)| json!([actor, action])));
}

#[sqlx::test]
async fn only_pictures_of_a_limited_size_are_taken(pool: PgPool) {
    let (app, room) = site(pool).await;
    let invalid = (StatusCode::UNPROCESSABLE_ENTITY, json!("invalid_picture"));
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    // The header of the request says something else, which does not matter
    for data in ["", svg, "<script>alert(1)</script>"] {
        assert_eq!(put(&app, room, "ann", data.into()).await, invalid, "{data}");
    }
    assert_eq!(put(&app, room, "ann", vec![0; 2 * 1024 * 1024]).await, invalid, "fits");
    assert_eq!(put(&app, room, "ann", vec![0; 2 * 1024 * 1024 + 1]).await.0, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(detail(&app, room).await, Value::Null);
    let status = send(&app, "PATCH", &format!("/api/rooms/{room}"), "ann", json!({ "name": "a".repeat(70_000) })).await.0;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "the limit of other routes stays");
}

#[sqlx::test]
async fn a_cover_changes_only_with_its_entry_and_goes_with_its_room(pool: PgPool) {
    let (app, room) = site(pool.clone()).await;
    let remove = async || ask(&app, "DELETE", room, &session("ann"), "", vec![]).await.status();
    assert_eq!(put(&app, room, "ann", png()).await.0, StatusCode::NO_CONTENT);
    let (before, address) = (stored(&pool).await, detail(&app, room).await);
    refuse_entries(&pool).await;
    assert_eq!(put(&app, room, "ann", png()).await.0, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(remove().await, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(stored(&pool).await == before);
    assert_eq!(detail(&app, room).await, address);
    allow_entries(&pool).await;

    assert_eq!(app.store.delete_room(room, None).await.unwrap(), Changed::Yes);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM room_covers").fetch_one(&pool).await.unwrap();
    assert_eq!((left, get(&app, room, "").await), (0, StatusCode::NOT_FOUND));
    assert!(!app.store.set_cover(room, b"jpeg", &by(Uuid::new_v4())).await.unwrap(), "the room is gone");
}

#[sqlx::test]
async fn a_known_cover_needs_no_query(options: PgPoolOptions, connect: PgConnectOptions) {
    let pool = options.max_connections(1).acquire_timeout(Duration::from_millis(300)).connect_with(connect).await.unwrap();
    let (app, room) = site(pool.clone()).await;
    put(&app, room, "ann", png()).await;
    let old = ask(&app, "GET", room, &session("vic"), "", vec![]).await.headers()["etag"].to_str().unwrap().to_owned();
    put(&app, room, "ann", png()).await;
    let response = ask(&app, "GET", room, &session("vic"), &old, vec![]).await;
    assert_eq!(response.status(), StatusCode::OK, "another picture");
    let etag = response.headers()["etag"].to_str().unwrap().to_owned();

    let _only = pool.acquire().await.unwrap();
    for known in [etag.clone(), format!("W/{etag}"), format!("{old}, {etag}")] {
        let response = ask(&app, "GET", room, &session("vic"), &known, vec![]).await;
        assert_eq!((response.status(), &response.headers()["etag"]), (StatusCode::NOT_MODIFIED, &etag.parse().unwrap()));
    }
    assert_eq!(get(&app, room, &session("vic")).await, StatusCode::INTERNAL_SERVER_ERROR, "the picture itself needs one");
}

#[sqlx::test]
async fn a_cover_follows_the_rule_of_its_room(pool: PgPool) {
    let (app, room) = site(pool).await;
    put(&app, room, "ann", png()).await;
    let address = Some(detail(&app, room).await);
    let (hidden, missing) = (Some(Value::Null), None);
    let pass = async |password: &str| {
        let response = enter(&app, room, &session("vic"), "192.0.2.1", password).await;
        let cookie = response.headers()["set-cookie"].to_str().unwrap().split_once(';').unwrap().0;
        format!("{}; {cookie}", session("vic"))
    };
    let etag = format!("\"{}\"", app.store.room(room).unwrap().cover.unwrap());
    let expect = async |cookies: &str, status: StatusCode, in_list: &Option<Value>| {
        assert_eq!(get(&app, room, cookies).await, status, "{cookies}");
        assert_eq!(&listed(&app, room, cookies).await, in_list, "{cookies}");
        let known = ask(&app, "GET", room, cookies, &etag, vec![]).await.status();
        assert_eq!(known == StatusCode::NOT_MODIFIED, status == StatusCode::OK, "{cookies}");
    };
    let (ok, refused) = (StatusCode::OK, StatusCode::FORBIDDEN);
    expect(&session("vic"), ok, &address).await;

    change(&app, room, json!({ "access": "password", "password": "first" })).await;
    let old = pass("first").await;
    expect(&old, ok, &address).await;
    change(&app, room, json!({ "password": "second" })).await;
    expect(&old, refused, &hidden).await;
    expect(&session("vic"), refused, &hidden).await;
    expect(&pass("second").await, ok, &address).await;
    assert_eq!(get(&app, room, "").await, refused, "a guest");

    change(&app, room, json!({ "access": "private" })).await;
    expect(&session("vic"), refused, &missing).await;
    invite(&app, room, "vic").await;
    expect(&session("vic"), ok, &address).await;
    let vic = app.store.invited_users(room).await.unwrap()[0].id;
    app.store.uninvite(room, vic, None).await.unwrap();
    expect(&session("vic"), refused, &missing).await;
    assert_eq!(get(&app, room, "").await, refused, "a guest");
    for host in ["ann", "adm"] {
        expect(&session(host), ok, &address).await;
    }
}

/// Live rooms of `ann`, `bob` and `cat`, and a service that takes pictures.
struct Live {
    app: Arc<App>,
    media: FakeMedia,
    rooms: [Uuid; 3],
    dir: TempDir,
    running: JoinHandle<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.running.abort();
    }
}

impl Live {
    async fn new(pool: PgPool, change: impl FnOnce(&mut Taking)) -> Self {
        let dir = TempDir::new().unwrap();
        let ffmpeg = dir.path().join("ffmpeg");
        std::os::unix::fs::symlink(FAKE_FFMPEG, &ffmpeg).unwrap();
        let mut config = config("/nonexistent".as_ref(), "http://127.0.0.1:9");
        config.taking.ffmpeg = ffmpeg;
        change(&mut config.taking);
        let app = app_from(pool, config).await;
        let mut rooms = [Uuid::nil(); 3];
        for (room, name) in rooms.iter_mut().zip(["ann", "bob", "cat"]) {
            let owner = add_user(&app, name, Role::Streamer).await;
            *room = add_live(&app.store, owner, Mode::Cohost).await.0;
        }
        let media = FakeMedia::default();
        media.show(&rooms.map(|room| (room, "c", true)));
        let running = {
            let (app, media) = (app.clone(), media.clone());
            tokio::spawn(async move { app.covers.run(&app.store, &media, &app.stop).await })
        };
        Self { app, media, rooms, dir, running }
    }

    /// What FFmpeg noted: its action, process and room.
    fn log(&self) -> Vec<[String; 3]> {
        let text = fs::read_to_string(self.dir.path().join("log")).unwrap_or_default();
        text.lines().map(|line| line.split(' ').map(String::from).collect::<Vec<_>>().try_into().unwrap()).collect()
    }

    fn taken(&self, room: Uuid) -> usize {
        self.log().iter().filter(|[action, _, of]| action == "start" && *of == room.to_string()).count()
    }

    /// Waits for a picture and gives its address.
    async fn picture(&self, room: Uuid) -> String {
        let wait = async {
            loop {
                if let Some(address) = detail(&self.app, room).await.as_str() {
                    return address.to_owned();
                }
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(5), wait).await.unwrap()
    }
}

#[sqlx::test]
async fn pictures_are_taken_only_where_somebody_asked(pool: PgPool) {
    let live = Live::new(pool, |taking| {
        (taking.refresh, taking.keep) = (Duration::from_millis(100), Duration::from_millis(1500));
    })
    .await;
    let [room, other, own] = live.rooms;
    sleep(Duration::from_millis(1200)).await;
    assert!(live.log().is_empty(), "nobody asked");
    assert_eq!(get(&live.app, room, "").await, StatusCode::NOT_FOUND);

    assert_eq!(put(&live.app, own, "cat", png()).await.0, StatusCode::NO_CONTENT);
    let own_address = detail(&live.app, own).await;
    let address = live.picture(room).await;
    let response = ask(&live.app, "GET", room, "", "", vec![]).await;
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    let etag = response.headers()["etag"].to_str().unwrap().to_owned();
    assert!(to_bytes(response.into_body(), 100).await.unwrap().ends_with(b"\n"));
    assert_ne!(etag, "");
    sleep(Duration::from_millis(1700)).await;
    let count = live.taken(room);
    assert!(count > 1, "it is refreshed");
    sleep(Duration::from_millis(500)).await;
    assert_eq!(live.taken(room), count, "nobody asks any more");
    assert_ne!(live.picture(room).await, address);
    assert_eq!((live.taken(other), live.taken(own)), (0, 0));
    assert_eq!(detail(&live.app, own).await, own_address);

    // The list counts too, but not for a closed room that only shows there
    change(&live.app, room, json!({ "access": "password", "password": "secret" })).await;
    sleep(Duration::from_millis(1700)).await;
    let count = live.taken(room);
    assert_eq!(listed(&live.app, room, &session("bob")).await, Some(Value::Null));
    sleep(Duration::from_millis(500)).await;
    assert_eq!(live.taken(room), count);
    assert!(live.taken(other) > 0);
    assert!(listed(&live.app, other, &session("cat")).await.unwrap().is_string());
}

#[sqlx::test]
async fn an_old_picture_is_not_given_out(pool: PgPool) {
    let live = Live::new(pool, |taking| taking.max_age = TAKEN_OFF + Duration::from_millis(1000)).await;
    let room = live.rooms[0];
    let start = std::time::Instant::now();
    live.picture(room).await;
    assert_eq!(get(&live.app, room, "").await, StatusCode::OK);
    sleep(Duration::from_millis(1100).saturating_sub(start.elapsed())).await;
    // It is due again only after 25 s
    while start.elapsed() < Duration::from_millis(1600) {
        assert_eq!(live.taken(room), 1);
        sleep(Duration::from_millis(100)).await;
    }
    assert_eq!((get(&live.app, room, "").await, detail(&live.app, room).await), (StatusCode::NOT_FOUND, Value::Null));
}

#[sqlx::test]
async fn one_picture_is_taken_at_a_time(pool: PgPool) {
    let live = Live::new(pool, |taking| taking.refresh = Duration::from_millis(50)).await;
    for room in live.rooms {
        live.picture(room).await;
    }
    sleep(Duration::from_millis(1000)).await;
    live.app.stop.cancel();
    let log = live.log();
    for pair in log.as_chunks::<2>().0 {
        assert_eq!((pair[0][0].as_str(), pair[1][0].as_str()), ("start", "end"), "{log:?}");
        assert_eq!(pair[0][1..], pair[1][1..], "{log:?}");
    }
    let counts = live.rooms.map(|room| live.taken(room));
    assert!(counts.iter().max().unwrap() - counts.iter().min().unwrap() <= 2, "each has its turn: {counts:?}");
}

#[sqlx::test]
async fn a_picture_goes_with_its_broadcast_or_for_a_cover(pool: PgPool) {
    let live = Live::new(pool, |_| {}).await;
    let [ended, interrupted, covered] = live.rooms;
    for room in live.rooms {
        live.picture(room).await;
    }
    let owner = live.app.store.room(ended).unwrap().owner_id.unwrap();
    assert_eq!(has_cover(&live.app, ended, "ann").await, json!(false), "a picture of the broadcast is none");
    live.app.store.end_broadcast(ended, &by(owner)).await.unwrap().unwrap();
    assert!(live.app.store.publisher_lost(interrupted, "c").await.unwrap());
    for room in [ended, interrupted] {
        assert_eq!((get(&live.app, room, "").await, detail(&live.app, room).await), (StatusCode::NOT_FOUND, Value::Null));
    }
    // A new broadcast does not show the picture of the last one
    let broadcast = live.app.store.create_broadcast(ended, None).await.unwrap().unwrap();
    live.app.store.set_composite_key(broadcast, "composite").await.unwrap();
    live.media.show(&[]);
    assert!(live.app.store.accept_publisher(ended, "d", PublishCredential::Composite("composite")).await.unwrap());
    assert!(live.app.store.picture_seen(broadcast, "d").await.unwrap());
    assert_eq!(detail(&live.app, ended).await, Value::Null);

    let before = detail(&live.app, covered).await;
    assert_eq!(put(&live.app, covered, "cat", png()).await.0, StatusCode::NO_CONTENT);
    let own = live.app.store.room(covered).unwrap().cover.unwrap();
    assert_eq!(detail(&live.app, covered).await, json!(format!("/api/rooms/{covered}/cover?v={own}")));
    assert_ne!(detail(&live.app, covered).await, before);
}

#[sqlx::test]
async fn a_hanging_ffmpeg_is_stopped(pool: PgPool) {
    let live = Live::new(pool, |taking| taking.time_limit = Duration::from_millis(500)).await;
    let [room, other, _] = live.rooms;
    let hang = live.dir.path().join("hang");
    fs::write(&hang, "").unwrap();
    assert_eq!(detail(&live.app, room).await, Value::Null);
    let wait = async {
        while live.log().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), wait).await.unwrap();
    fs::remove_file(hang).unwrap();
    let process = FilePath::new("/proc").join(&live.log()[0][1]).join("exe");
    assert!(process.exists());
    live.picture(other).await;
    assert!(!process.exists());
    assert_eq!(get(&live.app, room, "").await, StatusCode::NOT_FOUND);
}
