//! The requests about clips and MP4 files of replays.

use std::fs;

use livec_api::modules::recording::WaitingClip;

use super::*;

/// Adds a replay of 60 s without files.
pub async fn add_replay(app: &App, room: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    let sql = "INSERT INTO broadcasts (id, room_id, status, live_at, ended_at) VALUES ($1, $2, 'ended', now(), now())";
    sqlx::query(sql).bind(id).bind(room).execute(&app.store.pool).await.unwrap();
    let broadcast = app.store.unrecorded_broadcasts().await.unwrap().into_iter().find(|broadcast| broadcast.id == id).unwrap();
    app.store.save_recording(&broadcast, Some(60_000), 0).await.unwrap();
    id
}

/// Adds a finished clip without files.
pub async fn add_clip(app: &App, room: Uuid, replay: Uuid) -> Uuid {
    let range = Range { start_ms: 0, end_ms: 5000 };
    let NewClip::Added(id) = app.store.create_clip(room, replay, "clip", range, None).await.unwrap() else {
        unreachable!("refused")
    };
    finish(app, id, room, Some(5000)).await;
    id
}

async fn finish(app: &App, id: Uuid, room_id: Uuid, duration: Option<i64>) {
    let clip = WaitingClip { id, room_id, broadcast_id: Uuid::nil(), start_ms: 0, end_ms: 0 };
    app.store.finish_clip(&clip, duration).await.unwrap();
}

struct Clips {
    app: Arc<App>,
    room: Uuid,
    replay: Uuid,
    directory: TempDir,
}

impl Clips {
    /// A room of `ann` with a replay, and other users.
    async fn new(pool: PgPool) -> Self {
        let directory = TempDir::new().unwrap();
        let app = app_with(pool, directory.path(), "http://127.0.0.1:9").await;
        let ann = add_user(&app, "ann", Role::Streamer).await;
        add_user(&app, "bob", Role::Streamer).await;
        add_user(&app, "vic", Role::Viewer).await;
        let room = app.store.create_room(ann, "room", Mode::Standard, "", None).await.unwrap();
        let replay = add_replay(&app, room).await;
        let ready = directory.path().join(format!("ready/{replay}"));
        fs::create_dir_all(&ready).unwrap();
        fs::write(ready.join("0-00000.ts"), [0; 188]).unwrap();
        fs::write(ready.join("index.m3u8"), "#EXTINF:60.000000,\n0-00000.ts\n").unwrap();
        Self { app, room, replay, directory }
    }

    async fn send(&self, method: &str, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
        send(&self.app, method, &format!("/api/rooms/{}{path}", self.room), token, body).await
    }

    async fn create(&self, body: Value) -> (StatusCode, Value) {
        self.send("POST", &format!("/recordings/{}/clips", self.replay), "ann", body).await
    }

    async fn list(&self, token: &str) -> Value {
        self.send("GET", "/recordings", token, json!({})).await.1[0]["clips"].take()
    }
}

fn clip(name: &str, start_ms: i64, end_ms: i64) -> Value {
    json!({ "name": name, "start_ms": start_ms, "end_ms": end_ms })
}

fn refused(status: StatusCode, code: &str) -> (StatusCode, Value) {
    (status, json!({ "error": code }))
}

#[sqlx::test]
async fn hosts_manage_clips(pool: PgPool) {
    let c = Clips::new(pool).await;
    let (status, created) = c.create(clip(" first ", 10_000, 20_000)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let mut shown = json!([
        { "id": id, "name": "first", "start_ms": 10_000, "duration_ms": null, "url": null, "state": "preparing" }
    ]);
    assert_eq!(c.list("ann").await, shown);
    assert_eq!(c.list("vic").await, json!([]));
    let path = format!("/clips/{id}");
    assert_eq!(c.send("GET", &format!("{path}/file"), "ann", json!({})).await, refused(StatusCode::NOT_FOUND, "clip_not_found"));

    finish(&c.app, id, c.room, None).await;
    shown[0]["state"] = json!("failed");
    assert_eq!(c.list("ann").await, shown);
    assert_eq!(c.list("vic").await, json!([]));

    finish(&c.app, id, c.room, Some(12_000)).await;
    assert_eq!(c.send("PATCH", &path, "ann", json!({ "name": "second" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(c.send("PATCH", &path, "ann", json!({ "name": "second" })).await.0, StatusCode::NO_CONTENT, "no change");
    for token in ["ann", "vic"] {
        let mut clips = c.list(token).await;
        let url = clips[0]["url"].take();
        assert!(url.as_str().unwrap().starts_with(&format!("/clip/{}/{id}/", c.room)), "{url}");
        let ready = json!({
            "id": id, "name": "second", "start_ms": 10_000, "duration_ms": 12_000, "url": null, "state": "ready",
        });
        assert_eq!(clips, json!([ready]));
    }

    assert_eq!(c.send("DELETE", &path, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(c.list("ann").await, json!([]));
    for (method, body) in [("DELETE", json!({})), ("PATCH", json!({ "name": "x" }))] {
        assert_eq!(c.send(method, &path, "ann", body).await, refused(StatusCode::NOT_FOUND, "clip_not_found"));
    }
    let entries: Vec<Value> = audit(&c.app.store, &["actor", "action", "room", "detail"]).await;
    let entries: Vec<_> = entries.into_iter().filter(|entry| entry[1].as_str().unwrap().starts_with("clip")).collect();
    let expected = json!([
        ["ann", "clip.create", "room", { "name": "first", "start_ms": 10_000, "end_ms": 20_000 }],
        ["ann", "clip.rename", "room", { "changes": { "name": ["first", "second"] } }],
        ["ann", "clip.delete", "room", { "name": "second" }],
    ]);
    assert_eq!(json!(entries), expected);
}

#[sqlx::test]
async fn clips_have_limits(pool: PgPool) {
    let c = Clips::new(pool).await;
    add_user(&c.app, "adm", Role::Admin).await;
    let words = send(&c.app, "PUT", "/api/blocked-words", "adm", json!({ "words": ["bad"] })).await;
    assert_eq!(words.0, StatusCode::NO_CONTENT);
    let long = "x".repeat(101);
    for (body, code) in [
        (clip("", 0, 5000), "invalid_name"),
        (clip(&long, 0, 5000), "invalid_name"),
        (clip("b a d", 0, 5000), "blocked_word"),
        (clip("a", -1, 5000), "invalid_range"),
        (clip("a", 50_000, 60_001), "invalid_range"),
        (clip("a", 5000, 1000), "invalid_range"),
        (clip("a", 5000, 6999), "clip_too_short"),
    ] {
        assert_eq!(c.create(body.clone()).await, refused(StatusCode::UNPROCESSABLE_ENTITY, code), "{body}");
    }
    for _ in 0..5 {
        assert_eq!(c.create(clip("a", 58_000, 60_000)).await.0, StatusCode::CREATED);
    }
    let busy = refused(StatusCode::CONFLICT, "clips_waiting");
    assert_eq!(c.create(clip("a", 0, 5000)).await, busy);
    let id: Uuid = c.list("ann").await[0]["id"].as_str().unwrap().parse().unwrap();
    for name in ["", "bad"] {
        assert_eq!(c.send("PATCH", &format!("/clips/{id}"), "ann", json!({ "name": name })).await.0.as_u16(), 422);
    }

    sqlx::query("UPDATE clips SET duration_ms = 1").execute(&c.app.store.pool).await.unwrap();
    for _ in 5..50 {
        add_clip(&c.app, c.room, c.replay).await;
    }
    assert_eq!(c.create(clip("a", 0, 5000)).await, refused(StatusCode::CONFLICT, "too_many_clips"));
}

#[sqlx::test]
async fn at_once_no_more_clips_wait_than_allowed(pool: PgPool) {
    let c = Clips::new(pool).await;
    let results = futures_util::future::join_all((0..8).map(|_| c.create(clip("a", 0, 5000)))).await;
    assert_eq!(results.iter().filter(|(status, _)| *status == StatusCode::CREATED).count(), 5);
}

#[sqlx::test]
async fn clips_belong_to_their_room_and_its_hosts(pool: PgPool) {
    let c = Clips::new(pool).await;
    let id = add_clip(&c.app, c.room, c.replay).await;
    let bob = c.app.store.session_user("bob").await.unwrap().unwrap().id;
    let other = c.app.store.create_room(bob, "other", Mode::Standard, "", None).await.unwrap();
    for (method, path, code) in [
        ("POST", format!("recordings/{}/clips", c.replay), "recording_not_found"),
        ("POST", format!("recordings/{}/file", c.replay), "recording_not_found"),
        ("GET", format!("recordings/{}/file", c.replay), "recording_not_found"),
        // The kinds are apart
        ("GET", format!("recordings/{id}/file"), "recording_not_found"),
        ("PATCH", format!("clips/{id}"), "clip_not_found"),
        ("DELETE", format!("clips/{id}"), "clip_not_found"),
        ("POST", format!("clips/{id}/file"), "clip_not_found"),
        ("GET", format!("clips/{id}/file"), "clip_not_found"),
    ] {
        let body = clip("a", 0, 5000);
        let answer = send(&c.app, method, &format!("/api/rooms/{other}/{path}"), "bob", body.clone()).await;
        assert_eq!(answer, refused(StatusCode::NOT_FOUND, code), "{method} {path} in another room");
        for (token, status) in [("bob", 403), ("vic", 403), ("", 401)] {
            let answer = c.send(method, &format!("/{path}"), token, body.clone()).await;
            assert_eq!(answer.0.as_u16(), status, "{method} {path} by {token}");
        }
    }
    assert_eq!(c.list("ann").await.as_array().unwrap().len(), 1);
}

#[sqlx::test]
async fn hosts_get_mp4_files(pool: PgPool) {
    let c = Clips::new(pool).await;
    let path = format!("/recordings/{}/file", c.replay);
    let get = async || c.send("GET", &path, "ann", json!({})).await;
    assert_eq!(get().await, (StatusCode::OK, json!({ "state": "none" })));
    let preparing = (StatusCode::OK, json!({ "state": "preparing" }));
    assert_eq!(c.send("POST", &path, "ann", json!({})).await, preparing);
    assert_eq!(get().await, preparing);
    // There is no FFmpeg
    assert!(c.app.exporter.round(&c.app.store, &c.app.stop).await.unwrap());
    assert_eq!(get().await.1, json!({ "state": "failed", "code": "conversion_failed" }));
    assert_eq!(c.send("POST", &path, "ann", json!({})).await, preparing, "again");
    c.app.exporter.round(&c.app.store, &c.app.stop).await.unwrap();

    let downloads = c.directory.path().join("downloads");
    fs::create_dir_all(&downloads).unwrap();
    let id = add_clip(&c.app, c.room, c.replay).await;
    fs::write(downloads.join(format!("{id}.mp4")), "12345").unwrap();
    for method in ["GET", "POST"] {
        let (_, mut state) = c.send(method, &format!("/clips/{id}/file"), "ann", json!({})).await;
        let url = state["url"].take();
        assert_eq!(state, json!({ "state": "ready", "bytes": 5, "url": null }));
        let url = url.as_str().unwrap();
        assert!(url.starts_with(&format!("/download/{}/{id}/", c.room)) && url.ends_with(".mp4"), "{url}");
    }
}

#[sqlx::test]
async fn what_does_not_fit_on_the_disk_is_refused(pool: PgPool) {
    let directory = TempDir::new().unwrap();
    let c = Clips::new(pool.clone()).await;
    let mut full = config(directory.path(), "http://127.0.0.1:9");
    full.exporting.directory = c.directory.path().into();
    full.exporting.reserve = u64::MAX / 2;
    let c = Clips { app: app_from(pool, full).await, ..c };
    let expected = refused(StatusCode::CONFLICT, "disk_full");
    assert_eq!(c.create(clip("a", 0, 5000)).await, expected);
    assert_eq!(c.send("POST", &format!("/recordings/{}/file", c.replay), "ann", json!({})).await, expected);
    assert_eq!(c.list("ann").await, json!([]));
}
