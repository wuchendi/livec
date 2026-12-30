//! Who may enter a room, by every way in, and what they lose when that changes.

use livec_api::modules::{
    chat::ChatEvent,
    room::{Access, Holder},
};

use super::{
    clips::{add_clip, add_replay},
    transcodes::Low,
    *,
};

/// Somebody with cookies, as an address or a connection names them.
#[derive(Clone, Default)]
struct Viewer {
    name: &'static str,
    user: Option<Uuid>,
    cookies: String,
    has_pass: bool,
}

impl Viewer {
    fn guest() -> Self {
        Self { name: "guest", ..Self::default() }
    }

    fn user(name: &'static str, id: Uuid) -> Self {
        Self { name, user: Some(id), cookies: format!("__Host-livec={name}"), has_pass: false }
    }

    async fn with_pass(mut self, app: &Arc<App>, room: Uuid, password: &str) -> Self {
        let response = enter(app, room, &self.cookies, "192.0.2.1", password).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let cookie = response.headers()["set-cookie"].to_str().unwrap().split_once(';').unwrap().0;
        self.cookies = format!("{}; {cookie}", self.cookies);
        self.has_pass = true;
        self
    }

    fn holder(&self, app: &App, room: Uuid) -> Holder {
        Holder { user: self.user, entry: app.store.room(room).unwrap().entry().filter(|_| self.has_pass) }
    }
}

async fn answer(app: &Arc<App>, method: &str, path: &str, cookies: &str, body: Value) -> axum::response::Response {
    let request = request(method, path, "").header("cookie", cookies).body(Body::from(body.to_string())).unwrap();
    public_router(app.clone()).oneshot(request).await.unwrap()
}

async fn body(response: axum::response::Response) -> (StatusCode, Value) {
    let (status, bytes) = (response.status(), to_bytes(response.into_body(), 100_000).await.unwrap());
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

pub async fn enter(app: &Arc<App>, room: Uuid, cookies: &str, ip: &str, password: &str) -> axum::response::Response {
    let request = request("POST", &format!("/api/rooms/{room}/entry"), "").header("cookie", cookies).header("x-real-ip", ip);
    let body = json!({ "password": password }).to_string();
    public_router(app.clone()).oneshot(request.body(Body::from(body)).unwrap()).await.unwrap()
}

/// What the front gets when it asks about a file.
async fn file(app: &Arc<App>, path: &str, cookies: &str) -> StatusCode {
    let request = Request::get("/authorize/files").header("x-forwarded-uri", path).header("cookie", cookies);
    internal_router(app.clone()).oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status()
}

/// Connects a player like the media server does. Gives whether it may play.
async fn play(app: &Arc<App>, client: &str, stream: impl Into<Stream>, address: &str) -> bool {
    let stream = stream.into();
    // It leaves out the question mark only for WebRTC
    let (path, query) = address.split_once('?').unwrap();
    let param = if path.starts_with("/rtc/") { query.to_owned() } else { format!("?{query}") };
    let names = json!({ "vhost": stream.vhost(), "app": stream.app(), "stream": stream.to_string() });
    let mut hook = json!({ "action": "on_play", "client_id": client, "param": param });
    hook.as_object_mut().unwrap().extend(names.as_object().unwrap().clone());
    let request = Request::post("/hooks/srs?secret=hook").header("content-type", "application/json");
    let response = internal_router(app.clone()).oneshot(request.body(Body::from(hook.to_string())).unwrap()).await.unwrap();
    body(response).await.1["code"] == 0
}

async fn follow(app: &Arc<App>, room: Uuid, viewer: &Viewer) -> axum::response::Response {
    let path = format!("/api/rooms/{room}/messages?visitor=0123456789abcdef0123456789abcdef");
    answer(app, "GET", &path, &viewer.cookies, json!({})).await
}

pub async fn change(app: &Arc<App>, room: Uuid, change: Value) {
    let (status, body) = send(app, "PATCH", &format!("/api/rooms/{room}"), "ann", change).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

pub async fn invite(app: &Arc<App>, room: Uuid, name: &str) {
    assert!(app.store.invite(room, name, None).await.unwrap());
}

/// Who may go a way into a room that they may enter.
#[derive(Clone, Copy, PartialEq)]
enum For {
    All,
    Users,
    Hosts,
}

/// Every way in, with the answer to somebody who may go it, and who that is.
async fn try_everything(app: &Arc<App>, room: Uuid, viewer: &Viewer) -> Vec<(&'static str, StatusCode, StatusCode, For)> {
    let replay = add_replay(app, room).await;
    let clip = add_clip(app, room, replay).await;
    let path = format!("/api/rooms/{room}");
    let call = async |method: &str, suffix: &str, body: Value| {
        answer(app, method, &format!("{path}{suffix}"), &viewer.cookies, body).await.status()
    };
    let expires = unix_now() + 60;
    let flv = format!("/live/{room}.flv?{}", app.signer.query(room, &viewer.holder(app, room).to_query(), expires));
    let played = if play(app, "c", room, &flv).await { StatusCode::OK } else { StatusCode::FORBIDDEN };
    let report = json!({ "playing_ms": 1, "stalled_ms": 0 });
    let (ok, done) = (StatusCode::OK, StatusCode::NO_CONTENT);
    vec![
        ("detail", call("GET", "", json!({})).await, ok, For::All),
        ("cover", call("GET", "/cover", json!({})).await, ok, For::All),
        ("chat", follow(app, room, viewer).await.status(), ok, For::All),
        ("post", call("POST", "/messages", json!({ "text": "a" })).await, done, For::Users),
        ("take back", call("DELETE", "/messages/0", json!({})).await, StatusCode::CONFLICT, For::Users),
        ("report", call("POST", "/reports", json!({ "reason": "a" })).await, done, For::Users),
        ("playback", call("POST", "/playback", report).await, done, For::All),
        ("ask for a seat", call("POST", "/stage/seat", json!({})).await, done, For::Users),
        ("seat", call("GET", "/stage/seat", json!({})).await, ok, For::Users),
        ("replays", call("GET", "/recordings", json!({})).await, ok, For::Users),
        ("live file", file(app, &app.signer.live(room, expires), &viewer.cookies).await, done, For::All),
        ("replay file", file(app, &app.signer.replay(room, Uuid::new_v4(), expires), &viewer.cookies).await, done, For::All),
        ("clip file", file(app, &app.signer.clip(room, clip, expires), &viewer.cookies).await, done, For::All),
        ("replay as MP4", file(app, &app.signer.download(room, replay, expires), &viewer.cookies).await, done, For::Hosts),
        ("clip as MP4", file(app, &app.signer.download(room, clip, expires), &viewer.cookies).await, done, For::Hosts),
        ("state of a replay file", call("GET", &format!("/recordings/{replay}/file"), json!({})).await, ok, For::Hosts),
        ("state of a clip file", call("GET", &format!("/clips/{clip}/file"), json!({})).await, ok, For::Hosts),
        ("rename a clip", call("PATCH", &format!("/clips/{clip}"), json!({ "name": "b" })).await, done, For::Hosts),
        ("delete a clip", call("DELETE", &format!("/clips/{clip}"), json!({})).await, done, For::Hosts),
        ("player", played, ok, For::All),
    ]
}

#[sqlx::test]
async fn every_way_in_follows_the_rule(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let adm = add_user(&app, "adm", Role::Admin).await;
    let vic = add_user(&app, "vic", Role::Viewer).await;
    let ivy = add_user(&app, "ivy", Role::Viewer).await;
    for access in [Access::Open, Access::Password, Access::Private] {
        let new = json!({ "name": "a", "mode": "cohost", "access": access });
        let mut with_password = new.clone();
        with_password["password"] = json!("open sesame");
        let new = if access == Access::Password { with_password } else { new };
        let (status, created) = send(&app, "POST", "/api/rooms", "ann", new).await;
        assert_eq!(status, StatusCode::CREATED);
        let room: Uuid = created["id"].as_str().unwrap().parse().unwrap();
        invite(&app, room, "ivy").await;
        app.store.set_cover(room, b"jpeg", &by(ann)).await.unwrap();
        app.store.create_broadcast(room, None).await.unwrap().unwrap();

        let (guest, viewer) = (Viewer::guest(), Viewer::user("vic", vic));
        let mut viewers = vec![
            (guest.clone(), access == Access::Open),
            (viewer.clone(), access == Access::Open),
            (Viewer::user("ivy", ivy), access != Access::Password),
            (Viewer::user("ann", ann), true),
            (Viewer::user("adm", adm), true),
        ];
        if access == Access::Password {
            viewers.push((guest.with_pass(&app, room, "open sesame").await, true));
            viewers.push((viewer.with_pass(&app, room, "open sesame").await, true));
        }
        for (viewer, may_enter) in viewers {
            let is_host = ["ann", "adm"].contains(&viewer.name);
            for (way, status, success, who) in try_everything(&app, room, &viewer).await {
                // The front asks about a file of a closed room, and then the room refuses first
                let is_closed_file = way.ends_with("MP4") && !may_enter;
                let expected = match may_enter {
                    _ if who != For::All && viewer.user.is_none() && !is_closed_file => StatusCode::UNAUTHORIZED,
                    true if who != For::Hosts || is_host => success,
                    _ => StatusCode::FORBIDDEN,
                };
                assert_eq!(status, expected, "{way} of {} in {access:?}, pass: {}", viewer.name, viewer.has_pass);
            }
            let leave = answer(&app, "DELETE", &format!("/api/rooms/{room}/stage/seat"), &viewer.cookies, json!({})).await;
            assert_eq!(leave.status().is_success(), viewer.user.is_some(), "leaving always works");
        }
        let refused = answer(&app, "GET", &format!("/api/rooms/{room}"), "", json!({})).await;
        let (_, refused) = body(refused).await;
        match access {
            Access::Open => assert_eq!(refused["room"]["access"], "open"),
            Access::Password => assert_eq!(refused, json!({ "error": "room_password" })),
            Access::Private => assert_eq!(refused, json!({ "error": "room_private" })),
        }

        let names = async |token: &str| {
            let rooms = send(&app, "GET", "/api/rooms", token, json!({})).await.1;
            rooms.as_array().unwrap().iter().any(|listed| listed["id"] == json!(room) && listed["access"] == json!(access))
        };
        for token in ["ann", "adm", "ivy"] {
            assert!(names(token).await, "{token} sees the room in the list");
        }
        assert_eq!(names("vic").await, access != Access::Private);
        app.store.end_broadcast(room, &by(ann)).await.unwrap();
    }
}

#[sqlx::test]
async fn a_player_is_checked_with_the_holder_of_its_address(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let ivy = add_user(&app, "ivy", Role::Viewer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    invite(&app, room, "ivy").await;
    let address = async |viewer: &Viewer| {
        let detail = body(answer(&app, "GET", &format!("/api/rooms/{room}"), &viewer.cookies, json!({})).await).await.1;
        detail["playback"]["flv"].as_str().unwrap().to_owned()
    };
    let (guest, invited) = (address(&Viewer::guest()).await, address(&Viewer::user("ivy", ivy)).await);
    assert!(invited.contains(&format!("&user={ivy}&")) && !guest.contains("user="));

    change(&app, room, json!({ "access": "private" })).await;
    assert!(play(&app, "c", room, &invited).await);
    assert!(!play(&app, "c", room, &guest).await);
    assert!(!play(&app, "c", room, &guest.replace("&sig=", &format!("&user={ivy}&sig="))).await, "a changed address");

    // The database is not asked about open rooms
    change(&app, room, json!({ "access": "open" })).await;
    sqlx::query("ALTER TABLE users RENAME TO hidden").execute(&app.store.pool).await.unwrap();
    assert!(play(&app, "c", room, &invited).await);
}

#[sqlx::test]
async fn a_password_gives_a_pass(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{room}");
    let error = async |response| body(response).await.1["error"].take();
    assert_eq!(error(enter(&app, room, "", "192.0.2.1", "open sesame").await).await, "no_room_password");
    change(&app, room, json!({ "access": "password", "password": "open sesame" })).await;

    let response = enter(&app, room, "", "192.0.2.1", "open sesame").await;
    let cookie = response.headers()["set-cookie"].to_str().unwrap().to_owned();
    let (pair, attributes) = cookie.split_once("; ").unwrap();
    assert!(pair.starts_with(&format!("__Host-livec-{room}=")) && !cookie.contains("sesame"));
    assert_eq!(attributes, "Max-Age=2592000; Path=/; HttpOnly; Secure; SameSite=Lax");

    // A pass belongs to one room
    let other = app.store.create_room(ann, "b", Mode::Standard, "", None).await.unwrap();
    change(&app, other, json!({ "access": "password", "password": "open sesame" })).await;
    let moved = pair.replace(&room.to_string(), &other.to_string());
    assert_eq!(answer(&app, "GET", &format!("/api/rooms/{other}"), &moved, json!({})).await.status(), StatusCode::FORBIDDEN);

    // Everything but the password leaves the pass valid
    change(&app, room, json!({ "name": "b", "access": "password" })).await;
    assert_eq!(answer(&app, "GET", &path, pair, json!({})).await.status(), StatusCode::OK);
    change(&app, room, json!({ "password": "open sesame" })).await;
    assert_eq!(answer(&app, "GET", &path, pair, json!({})).await.status(), StatusCode::FORBIDDEN, "set again");
}

#[sqlx::test]
async fn wrong_room_passwords_pause_an_address(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    change(&app, room, json!({ "access": "password", "password": "open sesame" })).await;
    let (attacker, neighbor) = ("2001:db8:1:2::1", "2001:db8:1:2:ffff::9");
    let wrong = |ip| enter(&app, room, "__Host-livec=vic", ip, "close sesame");
    for _ in 0..19 {
        assert_eq!(
            body(wrong(attacker).await).await,
            (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": "wrong_room_password" }))
        );
    }
    assert_eq!(enter(&app, room, "", attacker, "open sesame").await.status(), StatusCode::NO_CONTENT, "not counted");
    assert_eq!(wrong(neighbor).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    for ip in [attacker, neighbor] {
        let answer = body(enter(&app, room, "", ip, "open sesame").await).await;
        assert_eq!(answer, (StatusCode::TOO_MANY_REQUESTS, json!({ "error": "too_many_passwords" })));
    }
    assert_eq!(enter(&app, room, "", "192.0.2.7", "open sesame").await.status(), StatusCode::NO_CONTENT);
    assert!(sign_in_from(&app, attacker, "vic", "password").await.is_ok(), "sign-in has a limit of its own");

    let (entries, total) = app.store.audit_log(1, Some("room"), None).await.unwrap();
    assert_eq!(total, 1 + 20 + 1, "a pause has one entry");
    let refused: Vec<_> = entries.iter().map(|e| (e.action.as_str(), e.actor.as_deref(), e.detail.clone().unwrap())).collect();
    assert_eq!(refused[0], ("room.refuse_password", None, json!({ "reason": "too_many_passwords" })));
    assert_eq!(refused[1], ("room.refuse_password", Some("vic"), json!({ "reason": "wrong_password" })));
    let (all, _) = app.store.audit_log(1, None, Some("sesame")).await.unwrap();
    assert!(all.is_empty() && !format!("{entries:?}").contains("sesame"));
}

#[sqlx::test]
async fn hosts_choose_the_access(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{room}");
    let long = "x".repeat(65);
    for refused in [
        json!({ "access": "password" }),
        json!({ "access": "password", "password": "abc" }),
        json!({ "access": "password", "password": long }),
        json!({ "password": "secret" }),
        json!({ "access": "private", "password": "secret" }),
    ] {
        let expected = (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": "invalid_room_password" }));
        assert_eq!(send(&app, "PATCH", &path, "ann", refused.clone()).await, expected, "{refused}");
        let mut new = refused.clone();
        (new["name"], new["mode"]) = (json!("b"), json!("standard"));
        assert_eq!(send(&app, "POST", "/api/rooms", "ann", new).await, expected, "new room with {refused}");
    }
    assert_eq!(send(&app, "PATCH", &path, "vic", json!({ "access": "private" })).await.0, StatusCode::FORBIDDEN);

    let hash = || app.store.room(room).unwrap().password_hash;
    change(&app, room, json!({ "access": "password", "password": "äöüß" })).await;
    let first = hash();
    assert!(first.as_ref().unwrap().starts_with("$argon2"));
    change(&app, room, json!({ "access": "password", "name": "b" })).await;
    assert_eq!(hash(), first, "an existing password stays");
    change(&app, room, json!({ "password": "second" })).await;
    assert_ne!(hash(), first);
    let detail = send(&app, "GET", &path, "ann", json!({})).await.1;
    assert_eq!(detail["room"]["access"], "password");
    assert!(!detail.to_string().contains("argon2"));
    change(&app, room, json!({ "access": "private" })).await;
    assert_eq!(hash(), None);
    assert_eq!(send(&app, "PATCH", &path, "ann", json!({ "access": "password" })).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    let expected = json!([
        ["room.update", { "changes": { "access": ["open", "password"] }, "is_password_reset": true }],
        ["room.update", { "changes": { "name": ["a", "b"] } }],
        ["room.update", { "changes": {}, "is_password_reset": true }],
        ["room.update", { "changes": { "access": ["password", "private"] } }],
    ]);
    assert_eq!(json!(audit(&app.store, &["action", "detail"]).await), expected);
}

#[sqlx::test]
async fn hosts_invite_users(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let vic = add_user(&app, "vic", Role::Viewer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{room}/invitations");
    let call = async |method: &str, path: &str, token: &str, name: &str| {
        send(&app, method, path, token, json!({ "username": name })).await
    };
    for method in ["GET", "POST"] {
        assert_eq!(call(method, &path, "vic", "vic").await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(method, &path, "", "vic").await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(call("POST", &path, "ann", "nobody").await, (StatusCode::NOT_FOUND, json!({ "error": "user_not_found" })));
    for name in ["vic", " Vic "] {
        assert_eq!(call("POST", &path, "ann", name).await.0, StatusCode::NO_CONTENT);
    }
    for access in [json!({ "access": "private" }), json!({ "access": "open" }), json!({ "access": "private" })] {
        change(&app, room, access).await;
        assert_eq!(call("GET", &path, "ann", "").await.1, json!([{ "id": vic, "username": "vic" }]));
    }

    let enters = async || send(&app, "GET", &format!("/api/rooms/{room}"), "vic", json!({})).await.0;
    assert_eq!(enters().await, StatusCode::OK);
    app.store.ban_user(vic, None).await.unwrap();
    assert!(app.store.room(room).unwrap().invited.is_empty());
    app.store.unban_user(vic, None).await.unwrap();
    app.store.create_session(vic, "vic", None).await.unwrap();
    assert_eq!(enters().await, StatusCode::OK, "the invitation counts again");

    let own = format!("{path}/{vic}");
    assert_eq!(call("DELETE", &own, "vic", "").await.0, StatusCode::FORBIDDEN);
    assert_eq!(call("DELETE", &own, "ann", "").await.0, StatusCode::NO_CONTENT);
    assert_eq!(call("DELETE", &own, "ann", "").await.0, StatusCode::NOT_FOUND);
    assert_eq!(enters().await, StatusCode::FORBIDDEN);
    let entries = audit(&app.store, &["actor", "action", "room", "detail"]).await;
    let invited: Vec<_> = entries.into_iter().filter(|entry| entry[1] != "room.update").collect();
    let detail = json!({ "user": "vic" });
    assert_eq!(json!(invited), json!([["ann", "room.invite", "a", detail], ["ann", "room.uninvite", "a", detail]]));
}

/// Somebody who uses everything that a room offers.
struct Watching {
    viewer: Viewer,
    hls: String,
    /// Addresses of the replay and its clip.
    replays: Vec<String>,
    /// Addresses of MP4 files, for hosts.
    downloads: Vec<String>,
    chat: Follower,
    seat: Option<Uuid>,
}

/// A live co-host room with a replay.
struct Show {
    app: Arc<App>,
    media: FakeMedia,
    reconciler: Reconciler<FakeMedia, FakeStage>,
    room: Uuid,
    broadcast: Uuid,
}

impl Show {
    async fn new(pool: PgPool) -> Self {
        let app = app(pool).await;
        let ann = add_user(&app, "ann", Role::Streamer).await;
        let (room, _) = add_live(&app.store, ann, Mode::Cohost).await;
        app.store.end_broadcast(room, &by(ann)).await.unwrap();
        let recorded = app.store.unrecorded_broadcasts().await.unwrap();
        app.store.save_recording(&recorded[0], Some(10_000), 0).await.unwrap();
        add_clip(&app, room, recorded[0].id).await;
        let broadcast = app.store.create_broadcast(room, None).await.unwrap().unwrap();
        app.store.set_composite_key(broadcast, "composite").await.unwrap();
        assert!(app.store.accept_publisher(room, "c", PublishCredential::Composite("composite")).await.unwrap());
        assert!(app.store.picture_seen(broadcast, "c").await.unwrap());
        let media = FakeMedia::default();
        media.show(&[(room, "c", true)]);
        let reconciler = Reconciler::new(app.store.clone(), media.clone(), FakeStage::default(), "rtmp://srs/live".into());
        Self { app, media, reconciler, room, broadcast }
    }

    async fn user(&self, name: &'static str, role: Role) -> Viewer {
        Viewer::user(name, add_user(&self.app, name, role).await)
    }

    /// Uses the addresses that the room gives. The name of the viewer is the client id of the player.
    async fn watch(&self, viewer: Viewer) -> Watching {
        let path = format!("/api/rooms/{}", self.room);
        let get = async |path: &str| body(answer(&self.app, "GET", path, &viewer.cookies, json!({})).await).await.1;
        let detail = get(&path).await;
        let flv = detail["playback"]["flv"].as_str().unwrap();
        assert!(play(&self.app, viewer.name, self.room, flv).await, "{}", viewer.name);
        self.list(viewer.name, true);
        // Guests get no list
        let list = get(&format!("{path}/recordings")).await;
        let replay = &list[0];
        let clip = &replay["clips"][0];
        let replays = [&replay["url"], &clip["url"]].into_iter().filter_map(|url| url.as_str().map(String::from)).collect();
        let is_host = detail["room"]["can_manage"] == true;
        let ids = [&replay["id"], &clip["id"]].into_iter().filter(|_| is_host).map(|id| id.as_str().unwrap().parse().unwrap());
        let downloads = ids.map(|id| self.app.signer.download(self.room, id, unix_now() + 60)).collect();
        let mut chat = Follower(follow(&self.app, self.room, &viewer).await.into_body().into_data_stream());
        assert_eq!(chat.next().await["type"], "history");
        let mut seat = None;
        if let Some(user) = viewer.user {
            let asked = answer(&self.app, "POST", &format!("{path}/stage/seat"), &viewer.cookies, json!({})).await;
            assert_eq!(asked.status(), StatusCode::NO_CONTENT);
            let id = self.app.store.seat(self.broadcast, user).await.unwrap().unwrap().id;
            assert_eq!(self.app.store.accept_member(self.broadcast, id, None).await.unwrap(), Accepted::Yes);
            seat = Some(id);
        }
        let hls = detail["playback"]["hls"].as_str().unwrap().to_owned();
        let mut watching = Watching { viewer, hls, replays, downloads, chat, seat };
        self.expect(&mut watching, true).await;
        watching
    }

    /// Makes the media server list a player of the room.
    fn list(&self, client: &str, is_settled: bool) {
        let player = Player { client_id: client.into(), stream: self.room.to_string(), is_settled };
        self.media.players.lock().unwrap().get_or_insert_default().push(player);
    }

    fn disconnected(&self) -> Vec<String> {
        self.media.disconnected.lock().unwrap().clone()
    }

    /// Checks that the viewer still has everything, or nothing.
    async fn expect(&self, watching: &mut Watching, has_access: bool) {
        let Watching { viewer, hls, replays, downloads, chat, seat } = watching;
        let name = viewer.name;
        assert_eq!(self.disconnected().contains(&name.to_owned()), !has_access, "player of {name}");
        for path in replays.iter().chain(&*downloads).chain([&*hls]) {
            assert_eq!(file(&self.app, path, &viewer.cookies).await.is_success(), has_access, "{path} for {name}");
        }
        if has_access {
            self.app.store.chat().send(self.room, &ChatEvent::Delete { id: 7 });
            while chat.next().await != json!({ "type": "delete", "id": 7 }) {}
        } else {
            let end = async { while chat.0.next().await.is_some() {} };
            assert!(timeout(Duration::from_secs(5), end).await.is_ok(), "chat of {name}");
        }
        if let Some(seat) = seat {
            let status: String = sqlx::query_scalar("SELECT status FROM stage_members WHERE id = $1")
                .bind(*seat)
                .fetch_one(&self.app.store.pool)
                .await
                .unwrap();
            assert_eq!(status, if has_access { "accepted" } else { "removed" }, "seat of {name}");
        }
    }

    async fn round(&mut self) {
        self.reconciler.round().await.unwrap();
    }
}

#[sqlx::test]
async fn a_new_password_leaves_only_hosts(pool: PgPool) {
    let mut show = Show::new(pool).await;
    change(&show.app, show.room, json!({ "access": "password", "password": "first" })).await;
    let guest = Viewer::guest().with_pass(&show.app, show.room, "first").await;
    let vic = show.user("vic", Role::Viewer).await.with_pass(&show.app, show.room, "first").await;
    let mut lost = [show.watch(guest).await, show.watch(vic).await];
    let mut kept = show.watch(show.user("adm", Role::Admin).await).await;
    show.round().await;
    change(&show.app, show.room, json!({ "name": "new", "access": "password" })).await;
    show.round().await;
    for watching in lost.iter_mut().chain([&mut kept]) {
        show.expect(watching, true).await;
    }

    change(&show.app, show.room, json!({ "password": "second" })).await;
    show.round().await;
    show.expect(&mut kept, true).await;
    for watching in &mut lost {
        show.expect(watching, false).await;
    }
}

#[sqlx::test]
async fn a_withdrawn_invitation_ends_everything_of_that_user(pool: PgPool) {
    let mut show = Show::new(pool).await;
    let (vic, ivy) = (show.user("vic", Role::Viewer).await, show.user("ivy", Role::Viewer).await);
    let (app, room, user) = (show.app.clone(), show.room, vic.user.unwrap());
    for name in ["vic", "ivy"] {
        invite(&app, room, name).await;
    }
    change(&app, room, json!({ "access": "private" })).await;
    let (mut lost, mut kept) = (show.watch(vic).await, show.watch(ivy).await);
    let mut host = show.watch(show.user("adm", Role::Admin).await).await;
    assert!(app.store.uninvite(room, user, None).await.unwrap());
    show.round().await;
    show.expect(&mut lost, false).await;
    show.expect(&mut kept, true).await;
    show.expect(&mut host, true).await;
}

#[sqlx::test]
async fn whep_viewers_who_lose_access_are_disconnected(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let (vic, ivy) = (add_user(&app, "vic", Role::Viewer).await, add_user(&app, "ivy", Role::Viewer).await);
    let (room, _) = add_live(&app.store, ann, Mode::Standard).await;
    let media = FakeMedia::default();
    media.show(&[(room, "c", true)]);
    let mut reconciler = Reconciler::new(app.store.clone(), media.clone(), FakeStage::default(), "rtmp://srs/live".into());
    let watch = async |viewer: &Viewer, client: &str| {
        let detail = body(answer(&app, "GET", &format!("/api/rooms/{room}"), &viewer.cookies, json!({})).await).await.1;
        let whep = detail["playback"]["whep"].as_str().unwrap();
        assert!(play(&app, client, room, whep).await, "{client}");
        let player = Player { client_id: client.into(), stream: room.to_string(), is_settled: true };
        media.players.lock().unwrap().get_or_insert_default().push(player);
        whep.to_owned()
    };
    let disconnected = || std::mem::take(&mut *media.disconnected.lock().unwrap());

    change(&app, room, json!({ "access": "password", "password": "first" })).await;
    let old = watch(&Viewer::guest().with_pass(&app, room, "first").await, "guest").await;
    watch(&Viewer::user("ann", ann), "host").await;
    reconciler.round().await.unwrap();
    assert!(disconnected().is_empty());
    change(&app, room, json!({ "password": "second" })).await;
    reconciler.round().await.unwrap();
    assert_eq!(disconnected(), ["guest"]);
    assert!(!play(&app, "again", room, &old).await);

    *media.players.lock().unwrap() = None;
    for name in ["vic", "ivy"] {
        invite(&app, room, name).await;
    }
    change(&app, room, json!({ "access": "private" })).await;
    watch(&Viewer::user("vic", vic), "vic").await;
    watch(&Viewer::user("ivy", ivy), "ivy").await;
    reconciler.round().await.unwrap();
    assert!(disconnected().is_empty());
    assert!(app.store.uninvite(room, vic, None).await.unwrap());
    reconciler.round().await.unwrap();
    assert_eq!(disconnected(), ["vic"]);
}

#[sqlx::test]
async fn viewers_of_a_lower_quality_who_lose_access_lose_it(pool: PgPool) {
    let mut low = Low::new(pool, |_| {}).await;
    let (app, room) = (low.app.clone(), low.room);
    let (vic, ivy) = (add_user(&app, "vic", Role::Viewer).await, add_user(&app, "ivy", Role::Viewer).await);
    for name in ["vic", "ivy"] {
        invite(&app, room, name).await;
    }
    change(&app, room, json!({ "access": "private" })).await;
    let path = format!("/api/rooms/{room}/playback/720");
    for cookies in ["", "__Host-livec=other"] {
        let refused = body(answer(&app, "POST", &path, cookies, json!({})).await).await;
        assert_eq!(refused, (StatusCode::FORBIDDEN, json!({ "error": "room_private" })));
    }

    let stream = low.stream(720);
    low.show(stream, 0);
    let mut files = vec![];
    for viewer in [Viewer::user("vic", vic), Viewer::user("ivy", ivy)] {
        let (status, playback) = body(answer(&app, "POST", &path, &viewer.cookies, json!({})).await).await;
        assert_eq!(status, StatusCode::OK, "{playback}");
        for way in ["flv", "whep"] {
            let address = playback[way].as_str().unwrap();
            assert!(play(&app, &format!("{}-{way}", viewer.name), stream, address).await, "{address}");
            // Unknown after a restart, so the name alone has to lead to the room
            low.list(&format!("{}-{way}", viewer.name), stream);
        }
        files.push((viewer.cookies, playback["hls"].as_str().unwrap().to_owned()));
    }
    low.list("unknown", stream);
    // FFmpeg is let in by the service and never counts as a viewer
    assert!(low.connect("on_play", room.into(), format!("?transcoder={}", low.key().await)).await);
    low.list("ffmpeg", room.into());
    for (cookies, path) in &files {
        assert_eq!(file(&app, path, cookies).await, StatusCode::NO_CONTENT);
        assert_eq!(file(&app, path, "").await, StatusCode::FORBIDDEN);
    }
    low.reconciler.round().await.unwrap();
    assert_eq!(std::mem::take(&mut *low.media.disconnected.lock().unwrap()), ["unknown"]);

    assert!(app.store.uninvite(room, vic, None).await.unwrap());
    low.reconciler.round().await.unwrap();
    assert_eq!(*low.media.disconnected.lock().unwrap(), ["vic-flv", "vic-whep", "unknown"]);
    assert_eq!(file(&app, &files[0].1, &files[0].0).await, StatusCode::FORBIDDEN);
    assert_eq!(file(&app, &files[1].1, &files[1].0).await, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn a_new_password_ends_lower_qualities(pool: PgPool) {
    let mut low = Low::new(pool, |_| {}).await;
    let (app, room, stream) = (low.app.clone(), low.room, low.stream(720));
    add_user(&app, "adm", Role::Admin).await;
    low.show(stream, 0);
    change(&app, room, json!({ "access": "password", "password": "first" })).await;
    let path = format!("/api/rooms/{room}/playback/720");
    let refused = (StatusCode::FORBIDDEN, json!({ "error": "room_password" }));
    assert_eq!(body(answer(&app, "POST", &path, "", json!({})).await).await, refused);

    let guest = Viewer::guest().with_pass(&app, room, "first").await;
    let mut addresses = vec![];
    for (name, cookies) in [("guest", &*guest.cookies), ("host", "__Host-livec=adm")] {
        let (status, playback) = body(answer(&app, "POST", &path, cookies, json!({})).await).await;
        assert_eq!(status, StatusCode::OK, "{playback}");
        for way in ["flv", "whep"] {
            let (client, address) = (format!("{name}-{way}"), playback[way].as_str().unwrap().to_owned());
            assert!(play(&app, &client, stream, &address).await, "{client}");
            low.list(&client, stream);
            addresses.push(address);
        }
    }
    low.reconciler.round().await.unwrap();
    assert!(low.media.disconnected.lock().unwrap().is_empty());

    change(&app, room, json!({ "password": "second" })).await;
    low.reconciler.round().await.unwrap();
    assert_eq!(*low.media.disconnected.lock().unwrap(), ["guest-flv", "guest-whep"]);
    for address in &addresses[..2] {
        assert!(!play(&app, "again", stream, address).await, "{address}");
    }
    assert_eq!(body(answer(&app, "POST", &path, &guest.cookies, json!({})).await).await, refused);
    let guest = Viewer::guest().with_pass(&app, room, "second").await;
    assert_eq!(answer(&app, "POST", &path, &guest.cookies, json!({})).await.status(), StatusCode::OK);
}

#[sqlx::test]
async fn the_transcoder_needs_no_access(pool: PgPool) {
    let mut low = Low::new(pool, |_| {}).await;
    let (app, room, stream) = (low.app.clone(), low.room, low.stream(720));
    let other = app.store.create_room(app.store.room(room).unwrap().owner_id.unwrap(), "b", Mode::Standard, "", None).await;
    let other = other.unwrap();
    low.show(stream, 0);
    let first = json!({ "access": "password", "password": "first" });
    change(&app, room, first.clone()).await;
    change(&app, other, first).await;
    let path = format!("/api/rooms/{room}/playback/720");
    assert_eq!(answer(&app, "POST", &path, "__Host-livec=ann", json!({})).await.status(), StatusCode::OK);
    let key = low.key().await;
    let read = format!("?transcoder={key}");
    assert!(low.connect("on_play", room.into(), read.clone()).await);
    low.list("ffmpeg", room.into());

    for closed in [json!({ "name": "a" }), json!({ "password": "second" }), json!({ "access": "private" })] {
        change(&app, room, closed.clone()).await;
        low.reconciler.round().await.unwrap();
        assert!(low.media.disconnected.lock().unwrap().is_empty(), "after {closed}");
        // Its key opens only the original of this room, and only in the way that FFmpeg reads it
        assert!(low.connect("on_play", room.into(), read.clone()).await, "after {closed}");
        assert!(!low.connect("on_play", room.into(), String::new()).await);
        assert!(!low.connect("on_play", room.into(), format!("?transcoder={}", "0".repeat(64))).await);
        assert!(!low.connect("on_play", other.into(), read.clone()).await);
        for quality in [720, 480] {
            assert!(!low.connect("on_play", low.stream(quality), format!("?vhost=low&transcoder={key}")).await);
        }
        assert_eq!(answer(&app, "GET", &format!("/api/rooms/{room}{read}"), "", json!({})).await.status(), StatusCode::FORBIDDEN);
    }
}

#[sqlx::test]
async fn an_open_room_that_becomes_private_keeps_who_is_invited(pool: PgPool) {
    let mut show = Show::new(pool).await;
    let (app, room) = (show.app.clone(), show.room);
    let mut lost = [show.watch(Viewer::guest()).await, show.watch(show.user("vic", Role::Viewer).await).await];
    let mut kept =
        [show.watch(show.user("ivy", Role::Viewer).await).await, show.watch(show.user("adm", Role::Admin).await).await];
    invite(&app, room, "ivy").await;
    show.round().await;
    change(&app, room, json!({ "access": "private" })).await;
    show.round().await;
    for watching in &mut kept {
        show.expect(watching, true).await;
    }
    for watching in &mut lost {
        show.expect(watching, false).await;
    }
}

#[sqlx::test]
async fn users_who_lose_their_rights_lose_closed_rooms(pool: PgPool) {
    let mut show = Show::new(pool).await;
    let (app, room) = (show.app.clone(), show.room);
    change(&app, room, json!({ "access": "private" })).await;
    let mut lost = vec![];
    for (name, role) in [("banned", Role::Viewer), ("deleted", Role::Viewer), ("former", Role::Admin)] {
        let viewer = show.user(name, role).await;
        if role != Role::Admin {
            invite(&app, room, name).await;
        }
        lost.push(show.watch(viewer).await);
    }
    let [banned, deleted, former] = [0, 1, 2].map(|index| lost[index].viewer.user.unwrap());
    assert!(app.store.ban_user(banned, None).await.unwrap());
    // The seat of a deleted user is gone with its row
    lost[1].seat = None;
    assert!(app.store.delete_user(deleted, None).await.unwrap());
    app.store.update_user(former, Some(Role::Viewer), None, None).await.unwrap().unwrap();
    show.round().await;
    for watching in &mut lost {
        show.expect(watching, false).await;
    }
}

#[sqlx::test]
async fn hosts_who_lose_their_rights_lose_mp4_files(pool: PgPool) {
    let show = Show::new(pool).await;
    let (app, room) = (show.app.clone(), show.room);
    let owner = app.store.room(room).unwrap().owner_id.unwrap();
    let adm = show.user("adm", Role::Admin).await;
    let ann = Viewer::user("ann", owner);
    let Watching { downloads, replays, .. } = show.watch(adm.clone()).await;
    assert_eq!((downloads.len(), replays.len()), (2, 2));
    let tries = async |viewer: &Viewer, path: &str| file(&app, path, &viewer.cookies).await;
    for path in &downloads {
        assert_eq!(tries(&ann, path).await, StatusCode::NO_CONTENT);
    }

    // They may still watch the open room
    app.store.update_user(adm.user.unwrap(), Some(Role::Viewer), None, None).await.unwrap().unwrap();
    for path in &downloads {
        assert_eq!(tries(&adm, path).await, StatusCode::FORBIDDEN);
        assert_eq!(tries(&Viewer::guest(), path).await, StatusCode::UNAUTHORIZED);
    }
    for path in &replays {
        assert_eq!(tries(&adm, path).await, StatusCode::NO_CONTENT);
    }

    // The second address of each kind is that of the clip
    let clip = app.store.recordings(room).await.unwrap()[0].clips[0].id;
    assert!(app.store.delete_clip(room, clip, None).await.unwrap());
    for (path, status) in [(&downloads[0], 204), (&downloads[1], 404), (&replays[0], 204), (&replays[1], 404)] {
        assert_eq!(tries(&ann, path).await.as_u16(), status, "{path} after the clip was deleted");
    }
}

#[sqlx::test]
async fn a_ban_ends_what_an_account_opened_with_a_password(pool: PgPool) {
    let mut show = Show::new(pool).await;
    change(&show.app, show.room, json!({ "access": "password", "password": "first" })).await;
    let vic = show.user("vic", Role::Viewer).await.with_pass(&show.app, show.room, "first").await;
    let user = vic.user.unwrap();
    let Watching { mut chat, .. } = show.watch(vic).await;
    assert!(show.app.store.ban_user(user, None).await.unwrap());
    show.round().await;
    assert_eq!(show.disconnected(), ["vic"]);
    assert!(timeout(Duration::from_secs(5), chat.0.next()).await.unwrap().is_none());
}

#[sqlx::test]
async fn a_deleted_room_closes_its_files_and_chat(pool: PgPool) {
    let mut show = Show::new(pool).await;
    let mut lost = show.watch(Viewer::guest()).await;
    let owner = show.app.store.room(show.room).unwrap().owner_id.unwrap();
    show.app.store.end_broadcast(show.room, &by(owner)).await.unwrap();
    assert_eq!(show.app.store.delete_room(show.room, None).await.unwrap(), Changed::Yes);
    show.media.show(&[]);
    show.round().await;
    show.expect(&mut lost, false).await;
}

#[sqlx::test]
async fn after_a_restart_unknown_players_leave_only_closed_rooms(pool: PgPool) {
    let mut show = Show::new(pool).await;
    show.list("old", true);
    show.list("new", false);
    show.round().await;
    assert!(show.disconnected().is_empty(), "guests may watch an open room");
    change(&show.app, show.room, json!({ "access": "private" })).await;
    show.round().await;
    assert_eq!(show.disconnected(), ["old"], "the callback of a new one may still wait for its answer");
}

#[sqlx::test]
async fn unreachable_servers_disconnect_nobody(pool: PgPool) {
    let mut show = Show::new(pool).await;
    let (vic, ivy) = (show.user("vic", Role::Viewer).await, show.user("ivy", Role::Viewer).await);
    let (app, room, user) = (show.app.clone(), show.room, vic.user.unwrap());
    for name in ["vic", "ivy"] {
        invite(&app, room, name).await;
    }
    change(&app, room, json!({ "access": "private" })).await;
    let mut kept = show.watch(ivy).await;
    let (mut lost, listed) = (show.watch(vic).await, show.media.players.lock().unwrap().clone());

    // An open chat asks the database, does not get an answer, and goes on
    sqlx::query("ALTER TABLE users RENAME TO hidden").execute(&app.store.pool).await.unwrap();
    let mut asking = Box::pin(kept.chat.0.next());
    app.store.access_changed();
    assert!(timeout(Duration::from_millis(500), &mut asking).await.is_err());
    assert!(show.reconciler.round().await.is_err());
    assert!(show.disconnected().is_empty());
    sqlx::query("ALTER TABLE hidden RENAME TO users").execute(&app.store.pool).await.unwrap();
    drop(asking);

    assert!(app.store.uninvite(room, user, None).await.unwrap());
    show.media.fail();
    *show.media.players.lock().unwrap() = None;
    assert!(show.reconciler.round().await.is_err());
    assert!(show.disconnected().is_empty());

    show.media.show(&[(room, "c", true)]);
    *show.media.players.lock().unwrap() = listed;
    show.round().await;
    show.expect(&mut lost, false).await;
    show.expect(&mut kept, true).await;
}

#[sqlx::test]
async fn a_changed_access_wakes_the_reconciler(pool: PgPool) {
    let show = Show::new(pool).await;
    let guest = show.watch(Viewer::guest()).await;
    let (app, media, stop) = (show.app.clone(), show.media.clone(), show.app.stop.clone());
    let running = tokio::spawn(show.reconciler.run(app.wake.clone(), stop.clone()));
    sleep(Duration::from_millis(500)).await;
    change(&app, show.room, json!({ "access": "private" })).await;
    let gone = async {
        while media.disconnected.lock().unwrap().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(3), gone).await.unwrap();
    assert!(media.disconnected.lock().unwrap().contains(&guest.viewer.name.to_owned()));
    stop.cancel();
    running.await.unwrap();
}
