//! Meetings: who may do what, and what happens to a session while people come and go.

use axum::{
    body::Bytes,
    extract::{OriginalUri, State},
};
use livec_api::servers::livekit::meeting_room;
use livekit_api::access_token::Claims;
use tracing_subscriber::{Layer, layer::SubscriberExt};

use super::*;

/// Paths of the requests that a pretended LiveKit got.
type Calls = Arc<Mutex<Vec<String>>>;

/// One field of a protobuf message.
fn field(number: u8, content: &[u8]) -> Vec<u8> {
    [&[number << 3 | 2, content.len().try_into().unwrap()], content].concat()
}

/// Answers like LiveKit: `vic` in every room has a camera, a microphone and the sound of a screen.
async fn livekit(State((calls, vic)): State<(Calls, Uuid)>, OriginalUri(uri): OriginalUri, _: Bytes) -> Vec<u8> {
    let method = uri.path().rsplit('/').next().unwrap().to_owned();
    calls.lock().unwrap().push(method.clone());
    match method.as_str() {
        "ListParticipants" => {
            let track = |sid: &str, kind: u8, source: u8| [field(1, sid.as_bytes()), vec![2 << 3, kind, 9 << 3, source]].concat();
            let tracks = [track("camera", 1, 1), track("microphone", 0, 2), track("sound", 0, 4)];
            let tracks: Vec<u8> = tracks.iter().flat_map(|track| field(4, track)).collect();
            field(1, &[field(2, vic.to_string().as_bytes()), tracks].concat())
        }
        "MutePublishedTrack" => field(1, &[]),
        _ => vec![],
    }
}

/// A meeting of the streamer ann. `vic` and `bob` are viewers, `adm` is an admin.
pub struct Meeting {
    pub app: Arc<App>,
    pub calls: Calls,
    pub stage: FakeStage,
    pub media: FakeMedia,
    pub reconciler: Reconciler<FakeMedia, FakeStage>,
    pub users: HashMap<String, Uuid>,
    pub id: Uuid,
}

impl Meeting {
    pub async fn new(pool: PgPool) -> Self {
        let store = Store::open(pool).await.unwrap();
        let mut users = HashMap::new();
        for (name, role) in [("ann", Role::Streamer), ("vic", Role::Viewer), ("bob", Role::Viewer), ("adm", Role::Admin)] {
            let id = store.create_user(name, "password", role, None).await.unwrap().unwrap();
            store.create_session(id, name, None).await.unwrap();
            users.insert(name.to_owned(), id);
        }
        let calls = Calls::default();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(livekit).with_state((calls.clone(), users["vic"]));
        tokio::spawn(async move { axum::serve(listener, router).await });
        let server = LiveKit::new(url, "k".into(), "s".into());
        let app = Arc::new(App::new(store.clone(), server, config("/nonexistent".as_ref(), "http://127.0.0.1:9")));
        let (media, stage) = (FakeMedia::default(), FakeStage::default());
        media.show(&[]);
        let reconciler = Reconciler::new(store, media.clone(), stage.clone(), "rtmp://srs/live".into());
        let (_, created) = send(&app, "POST", "/api/meetings", "ann", json!({ "name": "plans" })).await;
        let id = created["id"].as_str().unwrap().parse().unwrap();
        let mut meeting = Self { app, calls, stage, media, reconciler, users, id };
        meeting.show(&[]).await;
        meeting.round().await;
        meeting
    }

    pub async fn add(&mut self, name: &str) {
        self.users.insert(name.into(), add_user(&self.app, name, Role::Viewer).await);
    }

    pub async fn call(&self, method: &str, suffix: &str, token: &str, body: Value) -> (StatusCode, Value) {
        send(&self.app, method, &format!("/api/meetings/{}{suffix}", self.id), token, body).await
    }

    /// Asserts that a request is refused with the code.
    pub async fn refused(&self, method: &str, suffix: &str, token: &str, body: Value, code: &str) {
        assert_eq!(self.call(method, suffix, token, body).await.1, json!({ "error": code }), "{token} {method} {suffix}");
    }

    pub async fn done(&self, method: &str, suffix: &str, token: &str, body: Value) {
        let (status, body) = self.call(method, suffix, token, body).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{token} {method} {suffix}: {body}");
    }

    pub async fn join(&self, name: &str) -> Claims {
        let (status, body) = self.call("POST", "/stay", name, json!({})).await;
        assert_eq!((status, &body["url"]), (StatusCode::OK, &json!("wss://stage")), "{name}: {body}");
        TokenVerifier::with_api_key("k", "s").verify(body["token"].as_str().unwrap()).unwrap()
    }

    pub async fn session(&self, name: &str) -> Value {
        let (status, body) = self.call("GET", "/session", name, json!({})).await;
        assert_eq!(status, StatusCode::OK, "{name}: {body}");
        body
    }

    /// The names of the host and of the people, as `name` sees them.
    pub async fn people(&self, name: &str) -> (String, Vec<String>) {
        let session = self.session(name).await;
        let people = session["people"].as_array().unwrap();
        let host = people.iter().find(|person| person["id"] == session["host_id"]).unwrap();
        let text = |person: &Value| person["name"].as_str().unwrap().to_owned();
        (text(host), people.iter().map(text).collect())
    }

    /// The latest session.
    pub async fn session_id(&self) -> Uuid {
        let sql = "SELECT id FROM meeting_sessions ORDER BY started_at DESC LIMIT 1";
        sqlx::query_scalar(sql).fetch_optional(&self.app.store.pool).await.unwrap().unwrap_or_default()
    }

    pub async fn is_open(&self) -> bool {
        let sql = "SELECT EXISTS (SELECT 1 FROM meeting_sessions WHERE ended_at IS NULL)";
        sqlx::query_scalar(sql).fetch_one(&self.app.store.pool).await.unwrap()
    }

    pub async fn session_is_empty(&self) -> bool {
        let sql = "SELECT NOT EXISTS (SELECT 1 FROM meeting_stays WHERE status = 'present')";
        sqlx::query_scalar(sql).fetch_one(&self.app.store.pool).await.unwrap()
    }

    pub fn person(&self, name: &str) -> Person {
        Person { identity: self.users[name].to_string(), is_publishing: true, ..Person::default() }
    }

    /// Makes the stage server show these people in the latest session, and nothing else.
    pub async fn show(&self, names: &[&str]) {
        self.show_people(names.iter().map(|name| self.person(name)).collect()).await;
    }

    pub async fn show_people(&self, people: Vec<Person>) {
        let mut rooms = HashMap::new();
        if !people.is_empty() {
            rooms.insert(meeting_room(self.session_id().await), StageState { people, composites: vec![] });
        }
        *self.stage.stages.lock().unwrap() = Some(rooms);
    }

    pub async fn round(&mut self) {
        self.reconciler.round().await.unwrap();
    }

    /// Moves every stored time into the past.
    pub async fn wait(&self, seconds: i32) {
        for sql in [
            "UPDATE meeting_stays SET seen_at = seen_at - make_interval(secs => $1), joined_at = joined_at - make_interval(secs => $1)",
            "UPDATE meeting_sessions SET started_at = started_at - make_interval(secs => $1),
                 empty_at = empty_at - make_interval(secs => $1), screen_at = screen_at - make_interval(secs => $1)",
        ] {
            sqlx::query(sql).bind(f64::from(seconds)).execute(&self.app.store.pool).await.unwrap();
        }
    }

    /// Actor, action and user of the entries about meetings.
    pub async fn log(&self) -> Vec<Value> {
        let (entries, _) = self.app.store.audit_log(1, Some("meeting"), None).await.unwrap();
        let entry = |entry: &livec_api::modules::audit::AuditEntry| {
            let user = entry.detail.as_ref().map_or(Value::Null, |detail| detail["user"].clone());
            json!([entry.actor, entry.action.strip_prefix("meeting."), user])
        };
        entries.iter().rev().map(entry).collect()
    }
}

#[sqlx::test]
async fn a_meeting_is_created_changed_and_deleted(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let create = async |token: &str, body: Value| send(&m.app, "POST", "/api/meetings", token, body).await;
    assert_eq!(create("vic", json!({ "name": "a" })).await.0, StatusCode::FORBIDDEN);
    assert_eq!(create("", json!({ "name": "a" })).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(create("ann", json!({ "name": " " })).await.1["error"], "invalid_name");
    assert_eq!(create("ann", json!({ "name": "a", "password": "abc" })).await.1["error"], "invalid_meeting_password");
    let words = json!({ "words": ["forbidden"] });
    assert!(send(&m.app, "PUT", "/api/blocked-words", "adm", words).await.0.is_success());
    assert_eq!(
        create("adm", json!({ "name": "For Bidden" })).await,
        (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": "blocked_word" }))
    );
    m.refused("PATCH", "", "ann", json!({ "name": "forbidden" }), "blocked_word").await;
    assert_eq!(create("adm", json!({ "name": "other", "password": "secret" })).await.0, StatusCode::CREATED);

    m.join("vic").await;
    let list = async |token: &str| {
        let (_, list) = send(&m.app, "GET", "/api/meetings", token, json!({})).await;
        let entry = |e: &Value| json!([e["name"], e["creator"], e["has_password"], e["people"]]);
        list.as_array().unwrap().iter().map(entry).collect::<Vec<_>>()
    };
    let (plans, other) = (json!(["plans", "ann", false, 1]), json!(["other", "adm", true, 0]));
    assert_eq!(list("adm").await, [other, plans.clone()]);
    assert_eq!(list("ann").await, [plans]);
    assert!(list("vic").await.is_empty());
    let detail = m.call("GET", "", "vic", json!({})).await.1;
    let expected = json!({
        "id": m.id, "name": "plans", "creator": "ann", "can_manage": false, "has_password": false, "needs_password": false,
        "has_people": true, "me": { "id": m.users["vic"], "username": "vic", "role": "viewer" }
    });
    assert_eq!(detail, expected);

    for token in ["vic", "bob"] {
        for (method, body) in [("PATCH", json!({ "name": "x" })), ("DELETE", json!({}))] {
            m.refused(method, "", token, body, "forbidden").await;
        }
    }
    m.done("PATCH", "", "ann", json!({ "name": "new", "password": "secret" })).await;
    m.done("PATCH", "", "ann", json!({ "name": "new" })).await;
    m.done("PATCH", "", "adm", json!({ "password": null })).await;
    assert_eq!(m.people("vic").await.1, ["vic"], "nobody is interrupted");
    m.done("DELETE", "", "ann", json!({})).await;
    m.refused("GET", "", "ann", json!({}), "meeting_not_found").await;
    m.refused("POST", "/stay", "ann", json!({}), "meeting_not_found").await;
    m.done("DELETE", "/stay", "vic", json!({})).await;
    assert!(!m.is_open().await);

    let (entries, _) = m.app.store.audit_log(1, None, Some("NEW")).await.unwrap();
    let entries: Vec<_> = entries.iter().rev().map(|e| json!([e.actor, e.action, e.room, e.detail])).collect();
    let changes = json!({ "changes": { "name": ["plans", "new"], "has_password": [false, true] }, "is_password_reset": true });
    let expected = json!([
        ["ann", "meeting.update", "new", changes],
        ["adm", "meeting.update", "new", { "changes": { "has_password": [true, false] } }],
        ["ann", "meeting.leave", "new", { "user": "vic" }],
        ["ann", "meeting.end", "new", null],
        ["ann", "meeting.delete", "new", null],
    ]);
    assert_eq!(json!(entries), expected);
    let (entries, _) = m.app.store.audit_log(1, Some("meeting"), Some("plans")).await.unwrap();
    let join = &entries[0];
    assert_eq!((join.action.as_str(), join.meeting_id, join.room_id), ("meeting.join", Some(m.id), None));
    assert_eq!(join.room_owner.as_deref(), Some("ann"));
}

#[sqlx::test]
async fn nothing_works_without_the_offer(pool: PgPool) {
    let m = Meeting::new(pool.clone()).await;
    let without = Config { has_cohost: false, ..config("/nonexistent".as_ref(), "http://127.0.0.1:9") };
    let app = app_from(pool, without).await;
    let path = format!("/api/meetings/{}", m.id);
    let person = Uuid::new_v4();
    for (method, path) in [
        ("GET", "/api/meetings".to_owned()),
        ("POST", "/api/meetings".into()),
        ("GET", path.clone()),
        ("PATCH", path.clone()),
        ("DELETE", path.clone()),
        ("POST", format!("{path}/enter")),
        ("POST", format!("{path}/stay")),
        ("DELETE", format!("{path}/stay")),
        ("GET", format!("{path}/session")),
        ("PATCH", format!("{path}/session")),
        ("DELETE", format!("{path}/session")),
        ("DELETE", format!("{path}/people/{person}")),
        ("POST", format!("{path}/people/{person}/mute")),
        ("PUT", format!("{path}/screen")),
        ("DELETE", format!("{path}/screen")),
        ("GET", format!("{path}/messages")),
        ("POST", format!("{path}/messages")),
        ("DELETE", format!("{path}/messages/1")),
        ("GET", format!("{path}/mutes")),
        ("PUT", format!("{path}/mutes/{person}")),
        ("DELETE", format!("{path}/mutes/{person}")),
        ("POST", format!("{path}/reports")),
    ] {
        let body = json!({ "name": "a", "password": "secret", "text": "a", "reason": "a" });
        let refused = (StatusCode::CONFLICT, json!({ "error": "meetings_unavailable" }));
        assert_eq!(send(&app, method, &path, "ann", body.clone()).await, refused, "{method} {path}");
        // Whoever has the link sees the meeting
        if (method, path.matches('/').count()) != ("GET", 3) {
            assert_eq!(send(&m.app, method, &path, "", body).await.0, StatusCode::UNAUTHORIZED, "guest {method} {path}");
        }
    }
}

#[sqlx::test]
async fn a_pass_opens_only_its_meeting(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let ann = m.users["ann"];
    m.done("PATCH", "", "ann", json!({ "password": "open sesame" })).await;
    let (_, other) = send(&m.app, "POST", "/api/meetings", "ann", json!({ "name": "b", "password": "open sesame" })).await;
    let other = other["id"].as_str().unwrap().to_owned();
    let room = m.app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    access::change(&m.app, room, json!({ "access": "password", "password": "open sesame" })).await;

    let call = async |method: &str, path: &str, cookies: &str, ip: &str, body: Value| {
        let request = request(method, path, "").header("cookie", format!("__Host-livec=vic; {cookies}")).header("x-real-ip", ip);
        let request = request.body(Body::from(body.to_string())).unwrap();
        let response = public_router(m.app.clone()).oneshot(request).await.unwrap();
        let cookie = response.headers().get("set-cookie").map(|cookie| cookie.to_str().unwrap().to_owned());
        let bytes = to_bytes(response.into_body(), 10_000).await.unwrap();
        (cookie, serde_json::from_slice::<Value>(&bytes).unwrap_or_default())
    };
    let enter = async |id: &str, ip: &str, password: &str| {
        call("POST", &format!("/api/meetings/{id}/enter"), "", ip, json!({ "password": password })).await
    };
    let id = m.id.to_string();
    let pass = async |cookie: Option<String>| cookie.unwrap().split_once(';').unwrap().0.to_owned();
    let own = pass(enter(&id, "192.0.2.1", "open sesame").await.0).await;
    assert!(own.starts_with(&format!("__Host-livec-{id}=")) && !own.contains("sesame"));
    let of_other = pass(enter(&other, "192.0.2.1", "open sesame").await.0).await.replace(&other, &id);
    let of_room = access::enter(&m.app, room, "", "192.0.2.1", "open sesame").await;
    let of_room = of_room.headers()["set-cookie"].to_str().unwrap().split_once(';').unwrap().0.replace(&room.to_string(), &id);

    let needs_password = async |cookies: &str| {
        let (_, detail) = call("GET", &format!("/api/meetings/{id}"), cookies, "192.0.2.1", json!({})).await;
        detail["needs_password"].as_bool().unwrap()
    };
    let join = async |cookies: &str| {
        call("POST", &format!("/api/meetings/{id}/stay"), cookies, "192.0.2.1", json!({})).await.1["error"].take()
    };
    for wrong in ["", &of_other, &of_room] {
        assert!(needs_password(wrong).await);
        assert_eq!(join(wrong).await, "meeting_password", "{wrong}");
    }
    assert!(!needs_password(&own).await);
    assert_eq!(join(&own).await, json!(null));
    for name in ["ann", "adm"] {
        assert_eq!(m.call("GET", "", name, json!({})).await.1["needs_password"], false);
        m.join(name).await;
    }

    // The same password set again ends the pass, but not the stay
    m.done("PATCH", "", "ann", json!({ "password": "open sesame" })).await;
    assert_eq!(join("").await, json!(null), "a reload");
    m.done("DELETE", "/stay", "vic", json!({})).await;
    assert_eq!(join(&own).await, "meeting_password");

    // Rooms and meetings share the limit of an address
    for _ in 0..10 {
        assert_eq!(enter(&id, "192.0.2.9", "wrong").await.1, json!({ "error": "wrong_meeting_password" }));
        access::enter(&m.app, room, "", "192.0.2.9", "wrong").await;
    }
    assert_eq!(enter(&id, "192.0.2.9", "open sesame").await.1, json!({ "error": "too_many_passwords" }));
    assert!(enter(&id, "192.0.2.1", "open sesame").await.0.is_some());
    m.done("PATCH", "", "ann", json!({ "password": null })).await;
    assert_eq!(enter(&id, "192.0.2.1", "open sesame").await.1, json!({ "error": "no_meeting_password" }));
    assert_eq!(join("").await, json!(null));

    let (entries, _) = m.app.store.audit_log(1, Some("meeting"), None).await.unwrap();
    let refused: Vec<_> = entries.iter().filter(|entry| entry.action == "meeting.refuse_password").collect();
    assert_eq!(refused.len(), 10 + 1);
    assert_eq!(refused[0].detail, Some(json!({ "reason": "too_many_passwords" })));
    assert!(!format!("{entries:?}").contains("sesame"));
}

#[sqlx::test]
async fn ten_people_fit_into_a_meeting(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    let names: Vec<_> = (0..11).map(|number| format!("user{number}")).collect();
    for name in &names {
        m.add(name).await;
    }
    let joins = names.iter().map(|name| m.call("POST", "/stay", name, json!({})));
    let results = futures_util::future::join_all(joins).await;
    let refused: Vec<_> = results.iter().filter(|(status, _)| *status != StatusCode::OK).collect();
    assert_eq!(refused, [&(StatusCode::CONFLICT, json!({ "error": "meeting_full" }))]);
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM meeting_sessions").fetch_one(&m.app.store.pool).await.unwrap();
    assert_eq!(sessions, 1);
    m.refused("POST", "/stay", "ann", json!({}), "meeting_full").await;

    let inside = names.iter().zip(&results).find(|(_, (status, _))| *status == StatusCode::OK).unwrap().0;
    m.join(inside).await;
    assert_eq!(m.session(inside).await["people"].as_array().unwrap().len(), 10);
    m.done("DELETE", "/stay", inside, json!({})).await;
    m.join("ann").await;
}

#[sqlx::test]
async fn joining_and_ending_at_once_leaves_no_stay_behind(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for _ in 0..9 {
        m.join("ann").await;
        let (joined, ended) =
            tokio::join!(m.call("POST", "/stay", "vic", json!({})), m.call("DELETE", "/session", "ann", json!({})));
        assert_eq!((joined.0, ended.0), (StatusCode::OK, StatusCode::NO_CONTENT));
        let sql = "SELECT count(*) FROM meeting_stays y JOIN meeting_sessions s ON s.id = y.session_id
                   WHERE y.status = 'present' AND s.ended_at IS NOT NULL";
        assert_eq!(sqlx::query_scalar::<_, i64>(sql).fetch_one(&m.app.store.pool).await.unwrap(), 0);
        if m.is_open().await {
            assert_eq!(m.people("vic").await, ("vic".into(), vec!["vic".into()]), "joined after the end");
            m.done("DELETE", "/session", "vic", json!({})).await;
        } else {
            m.refused("GET", "/session", "vic", json!({}), "meeting_ended").await;
        }
    }
}

#[sqlx::test]
async fn a_token_allows_camera_and_microphone(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let claims = m.join("vic").await;
    assert_eq!((claims.sub.as_str(), claims.name.as_str()), (&*m.users["vic"].to_string(), "vic"));
    let grants = &claims.video;
    assert_eq!(grants.room, format!("meeting-{}", m.session_id().await));
    assert_eq!(grants.can_publish_sources, ["camera", "microphone"]);
    assert_eq!((grants.room_join, grants.can_publish_data, grants.can_update_own_metadata), (true, Some(false), Some(false)));
    let lifetime = u64::try_from(claims.exp).unwrap() - unix_now();
    assert!((290..=300).contains(&lifetime), "{lifetime}");
}

#[sqlx::test]
async fn a_second_tab_shares_the_stay(pool: PgPool) {
    let m = Meeting::new(pool).await;
    m.join("vic").await;
    m.join("bob").await;
    m.done("PATCH", "/session", "vic", json!({ "is_locked": true })).await;
    let (before, entries) = (m.session("bob").await, m.log().await);
    m.join("vic").await;
    m.join("bob").await;
    assert_eq!((m.session("bob").await, m.log().await), (before, entries));
}

#[sqlx::test]
async fn joins_are_limited(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for _ in 0..10 {
        m.join("vic").await;
    }
    let refused = (StatusCode::TOO_MANY_REQUESTS, json!({ "error": "too_many_requests" }));
    assert_eq!(m.call("POST", "/stay", "vic", json!({})).await, refused);
    m.join("bob").await;
    m.done("DELETE", "/stay", "vic", json!({})).await;
}

#[sqlx::test]
async fn a_locked_meeting_admits_nobody_new_but_its_creator(pool: PgPool) {
    let m = Meeting::new(pool).await;
    m.join("vic").await;
    m.done("PATCH", "/session", "vic", json!({ "is_locked": true })).await;
    m.done("PATCH", "/session", "vic", json!({ "is_locked": true })).await;
    assert_eq!(m.session("vic").await["is_locked"], true);
    for name in ["bob", "adm"] {
        m.refused("POST", "/stay", name, json!({}), "meeting_locked").await;
    }
    m.join("ann").await;
    m.done("PATCH", "/session", "ann", json!({ "is_locked": false })).await;
    m.join("bob").await;
    m.done("PATCH", "/session", "ann", json!({ "is_locked": true })).await;

    // An empty meeting is open again
    for name in ["ann", "vic", "bob"] {
        m.done("DELETE", "/stay", name, json!({})).await;
    }
    m.join("bob").await;
    let session = m.session("bob").await;
    assert_eq!((&session["host_id"], &session["is_locked"]), (&json!(m.users["bob"]), &json!(false)));
    let locks: Vec<_> = m.log().await.into_iter().filter(|e| e[1].as_str().unwrap().contains("lock")).collect();
    let expected = json!([["vic", "lock", null], ["ann", "unlock", null], ["ann", "lock", null]]);
    assert_eq!(json!(locks), expected);
}

#[sqlx::test]
async fn a_removed_person_returns_only_to_the_next_session(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    m.join("ann").await;
    m.join("vic").await;
    let vic = format!("/people/{}", m.users["vic"]);
    m.done("DELETE", &vic, "ann", json!({})).await;
    m.refused("DELETE", &vic, "ann", json!({}), "not_in_meeting").await;
    m.refused("GET", "/session", "vic", json!({}), "meeting_removed").await;
    m.refused("POST", "/stay", "vic", json!({}), "meeting_removed").await;

    // The token is still valid
    m.show(&["ann", "vic"]).await;
    m.round().await;
    assert_eq!(*m.stage.removed.lock().unwrap(), [m.users["vic"].to_string()]);

    // Also when everybody has left in between
    m.done("DELETE", "/stay", "ann", json!({})).await;
    m.refused("POST", "/stay", "vic", json!({}), "meeting_removed").await;
    m.join("ann").await;
    m.done("DELETE", "/session", "ann", json!({})).await;
    m.join("vic").await;
    assert_eq!(m.people("vic").await.0, "vic");
}

#[sqlx::test]
async fn nobody_removes_the_creator_or_an_admin(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "adm", "bob", "vic"] {
        m.join(name).await;
    }
    let person = |name: &str| format!("/people/{}", m.users[name]);
    m.refused("DELETE", &person("ann"), "ann", json!({}), "cannot_remove").await;
    m.done("PATCH", "/session", "ann", json!({ "host_id": m.users["bob"] })).await;
    for name in ["ann", "adm", "bob"] {
        m.refused("DELETE", &person(name), "bob", json!({}), "cannot_remove").await;
    }
    let session = m.session("bob").await;
    let removable = session["people"].as_array().unwrap().iter().map(|p| json!([p["name"], p["is_removable"]]));
    let expected = json!([["ann", false], ["adm", false], ["bob", false], ["vic", true]]);
    assert_eq!(json!(removable.collect::<Vec<_>>()), expected);
    m.done("DELETE", &person("vic"), "bob", json!({})).await;
    assert_eq!(m.people("ann").await.1, ["ann", "adm", "bob"]);

    // A ban still works
    m.app.store.ban_user(m.users["adm"], None).await.unwrap();
    assert_eq!(m.people("ann").await.1, ["ann", "bob"]);
}

#[sqlx::test]
async fn the_role_of_the_host_moves(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    m.join("vic").await;
    m.join("bob").await;
    m.join("adm").await;
    assert_eq!(m.people("adm").await, ("vic".into(), vec!["vic".into(), "bob".into(), "adm".into()]));

    // A new stay counts from its start
    m.done("DELETE", "/stay", "vic", json!({})).await;
    m.join("vic").await;
    assert_eq!(m.people("adm").await, ("bob".into(), vec!["bob".into(), "adm".into(), "vic".into()]));

    m.join("ann").await;
    assert_eq!(m.people("ann").await.0, "ann", "the creator came");
    let hand_over = |name: &str| json!({ "host_id": m.users[name] });
    m.done("PATCH", "/session", "ann", hand_over("vic")).await;
    m.refused("PATCH", "/session", "ann", hand_over("ann"), "forbidden").await;
    assert_eq!(m.people("ann").await.0, "vic");
    m.done("DELETE", "/stay", "adm", json!({})).await;
    m.refused("PATCH", "/session", "vic", hand_over("adm"), "not_in_meeting").await;

    // A short loss of the connection is no new stay, so the role stays where it was handed to
    m.show(&["vic", "bob"]).await;
    m.wait(20).await;
    m.round().await;
    m.join("ann").await;
    m.show(&["ann", "vic", "bob"]).await;
    m.wait(20).await;
    m.round().await;
    assert_eq!(m.people("ann").await.0, "vic");

    m.done("DELETE", "/stay", "ann", json!({})).await;
    assert_eq!(m.people("vic").await.0, "vic");
    m.join("ann").await;
    assert_eq!(m.people("vic").await.0, "ann", "back in a new stay");

    let handed: Vec<_> = m.log().await.into_iter().filter(|e| e[1] == "hand_over").collect();
    let expected =
        json!([[null, "hand_over", "bob"], [null, "hand_over", "ann"], ["ann", "hand_over", "vic"], [null, "hand_over", "ann"]]);
    assert_eq!(json!(handed), expected);
}

#[sqlx::test]
async fn absent_people_leave_after_30_seconds(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    for name in ["vic", "bob"] {
        m.join(name).await;
    }
    m.show(&["bob"]).await;
    m.wait(25).await;
    m.round().await;
    assert_eq!(m.people("bob").await, ("vic".into(), vec!["vic".into(), "bob".into()]));
    m.wait(10).await;
    m.round().await;
    assert_eq!(m.people("bob").await, ("bob".into(), vec!["bob".into()]));
    m.refused("GET", "/session", "vic", json!({}), "not_in_meeting").await;
    m.round().await;
    let expected = json!([
        ["ann", "create", null],
        ["vic", "join", null],
        ["bob", "join", null],
        [null, "leave", "vic"],
        [null, "hand_over", "bob"],
    ]);
    assert_eq!(json!(m.log().await), expected);
}

#[sqlx::test]
async fn an_empty_session_ends_after_5_minutes(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    m.join("vic").await;
    m.done("DELETE", "/stay", "vic", json!({})).await;
    let first = m.session_id().await;
    m.wait(290).await;
    m.round().await;
    m.join("vic").await;
    assert_eq!(m.session_id().await, first, "the same session");
    m.wait(290).await;
    m.show(&["vic"]).await;
    m.round().await;
    m.done("DELETE", "/stay", "vic", json!({})).await;
    m.wait(290).await;
    m.round().await;
    assert!(m.is_open().await, "the time starts again");
    m.wait(20).await;
    m.round().await;
    assert!(!m.is_open().await);
    assert_eq!(m.log().await.last(), Some(&json!([null, "end", null])));
    m.join("vic").await;
    assert_ne!(m.session_id().await, first);
}

#[sqlx::test]
async fn ending_or_deleting_closes_the_room(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    for (path, code) in [("/session", "meeting_ended"), ("", "meeting_not_found")] {
        m.join("ann").await;
        m.join("vic").await;
        m.show(&["ann", "vic"]).await;
        m.done("DELETE", path, "ann", json!({})).await;
        assert!(m.app.wake.notified().now_or_never().is_some());
        m.refused("GET", "/session", "vic", json!({}), code).await;
        m.round().await;
        let room = meeting_room(m.session_id().await);
        assert_eq!(m.stage.closed.lock().unwrap().last(), Some(&room));
    }
    let end = json!([["ann", "leave", null], ["ann", "leave", "vic"], ["ann", "end", null]]);
    let log = m.log().await;
    let mut ends = log[3..6].to_vec();
    ends.sort_by_key(|entry| (entry[1] == "end", entry[2].is_string()));
    assert_eq!(json!(ends), end);
}

#[sqlx::test]
async fn banned_and_deleted_users_leave_at_once(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    for (method, suffix, name) in [("PUT", "/ban", "vic"), ("DELETE", "", "bob"), ("DELETE", "", "ann")] {
        m.join(name).await;
        m.join("adm").await;
        m.show(&[name, "adm"]).await;
        m.done("PUT", "/screen", name, json!({})).await;
        let path = format!("/api/users/{}{suffix}", m.users[name]);
        assert_eq!(send(&m.app, method, &path, "adm", json!({})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(m.people("adm").await, ("adm".into(), vec!["adm".into()]));
        assert_eq!(m.session("adm").await["screen_id"], json!(null));
        m.round().await;
        assert_eq!(m.stage.removed.lock().unwrap().pop(), Some(m.users[name].to_string()));
        assert_eq!(m.call("POST", "/stay", name, json!({})).await.0, StatusCode::UNAUTHORIZED);
        let log = m.log().await;
        assert_eq!(log[log.len() - 2..], [json!(["adm", "leave", name]), json!([null, "hand_over", "adm"])]);
        m.done("DELETE", "/stay", "adm", json!({})).await;
    }
    assert_eq!(m.call("GET", "", "adm", json!({})).await.1["creator"], json!(null), "admins keep the meeting");
    m.done("PATCH", "", "adm", json!({ "name": "b" })).await;
}

#[sqlx::test]
async fn joining_and_a_ban_at_once_leave_no_stay(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    m.join("ann").await;
    for number in 0..10 {
        let name = format!("user{number}");
        m.add(&name).await;
        let user = m.users[&name];
        let join = m.call("POST", "/stay", &name, json!({}));
        if number % 2 == 0 {
            tokio::join!(join, m.app.store.ban_user(user, None)).1.unwrap();
        } else {
            tokio::join!(join, m.app.store.delete_user(user, None)).1.unwrap();
        }
        assert_eq!(m.people("ann").await, ("ann".into(), vec!["ann".into()]));
    }
}

#[sqlx::test]
async fn an_unreachable_server_ends_nothing(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    m.join("vic").await;
    m.join("bob").await;
    m.show(&["vic", "bob"]).await;
    m.round().await;
    m.stage.fail();
    m.wait(3600).await;
    m.round().await;
    assert_eq!(m.people("vic").await.1.len(), 2);
    m.show(&[]).await;
    m.round().await;
    assert_eq!(m.people("vic").await.1.len(), 2, "the time starts again");
    m.wait(29).await;
    m.round().await;
    assert_eq!(m.people("vic").await.1.len(), 2);
    m.wait(2).await;
    m.round().await;
    m.refused("GET", "/session", "vic", json!({}), "not_in_meeting").await;

    m.stage.fail();
    m.round().await;
    m.wait(3600).await;
    m.show(&[]).await;
    m.round().await;
    assert!(m.is_open().await, "the 5 min start again too");
    m.wait(301).await;
    m.round().await;
    assert!(!m.is_open().await);
}

#[sqlx::test]
async fn a_restart_in_the_middle_of_a_meeting(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    for name in ["ann", "vic", "bob"] {
        m.join(name).await;
    }
    m.done("PATCH", "/session", "ann", json!({ "host_id": m.users["vic"], "is_locked": true })).await;
    m.done("DELETE", &format!("/people/{}", m.users["bob"]), "vic", json!({})).await;
    let before = m.session("vic").await;
    m.wait(3600).await;
    m.reconciler = Reconciler::new(m.app.store.clone(), m.media.clone(), m.stage.clone(), "rtmp://srs/live".into());
    // Bob came back while nobody watched, and another session was never stored
    m.show(&["vic", "bob"]).await;
    let unknown = meeting_room(Uuid::new_v4());
    m.stage.stages.lock().unwrap().as_mut().unwrap().insert(unknown.clone(), StageState::default());
    m.round().await;
    let after = m.session("vic").await;
    for field in ["host_id", "is_locked", "screen_id"] {
        assert_eq!(after[field], before[field]);
    }
    assert_eq!(m.people("vic").await.1, ["ann", "vic"]);
    assert_eq!(*m.stage.removed.lock().unwrap(), [m.users["bob"].to_string()]);
    assert_eq!(*m.stage.closed.lock().unwrap(), [unknown]);
}

#[sqlx::test]
async fn stages_and_meetings_do_not_close_each_other(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    let room = m.app.store.create_room(m.users["ann"], "show", Mode::Cohost, "", None).await.unwrap();
    let broadcast = m.app.store.create_broadcast(room, None).await.unwrap().unwrap();
    m.join("vic").await;
    let host = Person { identity: "host".into(), ..Person::default() };
    let show = |m: &Meeting, session: Uuid, unknown: &[String]| {
        let state = |person: Person| StageState { people: vec![person], composites: vec![] };
        let known = [(broadcast.to_string(), state(host.clone())), (meeting_room(session), state(m.person("vic")))];
        let unknown = unknown.iter().map(|name| (name.clone(), StageState::default()));
        *m.stage.stages.lock().unwrap() = Some(known.into_iter().chain(unknown).collect());
    };
    let session = m.session_id().await;
    show(&m, session, &[]);
    m.round().await;
    assert!(m.stage.closed.lock().unwrap().is_empty() && m.stage.removed.lock().unwrap().is_empty());

    let mut unknown = vec![Uuid::new_v4().to_string(), meeting_room(Uuid::new_v4()), "meeting-x".into()];
    show(&m, session, &unknown);
    // Neither part needs the other or SRS
    m.media.fail();
    assert!(m.reconciler.round().await.is_err());
    m.stage.closed.lock().unwrap().sort();
    unknown.sort();
    assert_eq!(*m.stage.closed.lock().unwrap(), unknown);
    m.media.show(&[]);

    m.stage.closed.lock().unwrap().clear();
    let hide = async |from: &str, to: &str| {
        sqlx::query(AssertSqlSafe(format!("ALTER TABLE {from} RENAME TO {to}"))).execute(&m.app.store.pool).await.unwrap();
    };
    let [stage, meeting] = [unknown[0].clone(), unknown[1].clone()].map(|name| vec![name]);
    let (stage, meeting) = if stage[0].starts_with("meeting-") { (meeting, stage) } else { (stage, meeting) };
    show(&m, session, &[stage[0].clone(), meeting[0].clone()]);
    for (table, closed) in [("meeting_sessions", stage), ("whip_credentials", vec![]), ("broadcasts", meeting)] {
        hide(table, "hidden").await;
        let result = m.reconciler.round().await;
        hide("hidden", table).await;
        if table == "whip_credentials" {
            assert!(result.is_ok(), "does not use the table");
        } else {
            assert!(result.is_err());
            assert_eq!(*m.stage.closed.lock().unwrap(), closed, "without {table}");
        }
        m.stage.closed.lock().unwrap().clear();
    }
}

#[sqlx::test]
async fn one_person_at_a_time_shares_a_screen(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    for name in ["ann", "vic", "bob"] {
        m.join(name).await;
    }
    let screen = async |m: &Meeting| m.session("ann").await["screen_id"].take();
    m.refused("PUT", "/screen", "adm", json!({}), "not_in_meeting").await;
    let (vic, bob) = tokio::join!(m.call("PUT", "/screen", "vic", json!({})), m.call("PUT", "/screen", "bob", json!({})));
    let (holder, other) = if vic.0 == StatusCode::NO_CONTENT { ("vic", "bob") } else { ("bob", "vic") };
    assert_eq!(if holder == "vic" { bob } else { vic }, (StatusCode::CONFLICT, json!({ "error": "screen_taken" })));
    m.done("PUT", "/screen", holder, json!({})).await;
    assert_eq!(*m.calls.lock().unwrap(), ["UpdateParticipant"; 2]);
    let sources = m.join(holder).await.video.can_publish_sources;
    assert_eq!(sources, ["camera", "microphone", "screen_share", "screen_share_audio"]);

    m.done("DELETE", "/screen", other, json!({})).await;
    assert_eq!(screen(&m).await, json!(m.users[holder]));
    m.done("DELETE", "/screen", holder, json!({})).await;
    assert_eq!(m.calls.lock().unwrap().len(), 3);
    assert_eq!(m.join(holder).await.video.can_publish_sources.len(), 2);

    // Leaving gives it back
    m.done("PUT", "/screen", other, json!({})).await;
    m.done("DELETE", "/stay", other, json!({})).await;
    assert_eq!(screen(&m).await, json!(null));

    // A claim that leads to nothing ends, a shared screen does not
    m.done("PUT", "/screen", "ann", json!({})).await;
    m.show(&["ann", holder]).await;
    m.wait(14).await;
    m.round().await;
    assert_eq!(screen(&m).await, json!(m.users["ann"]));
    let ann = |shares_screen, may_share| Person { shares_screen, may_share, ..m.person("ann") };
    let (sharing, idle, person) = (ann(true, true), ann(false, true), m.person(holder));
    m.show_people(vec![sharing, person.clone()]).await;
    m.round().await;
    for _ in 0..2 {
        m.wait(14).await;
        m.round().await;
        assert_eq!(screen(&m).await, json!(m.users["ann"]));
    }
    m.stage.allowed.lock().unwrap().clear();
    m.show_people(vec![idle, person]).await;
    m.wait(16).await;
    m.round().await;
    assert_eq!(screen(&m).await, json!(null));
    let ann = (meeting_room(m.session_id().await), m.users["ann"].to_string(), false);
    assert_eq!(*m.stage.allowed.lock().unwrap(), [ann], "the right ends with the claim");
}

#[sqlx::test]
async fn a_round_corrects_the_right_to_share(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    m.join("ann").await;
    m.join("vic").await;
    m.done("PUT", "/screen", "ann", json!({})).await;
    let vic = Person { may_share: true, ..m.person("vic") };
    m.show_people(vec![m.person("ann"), vic]).await;
    m.round().await;
    let room = meeting_room(m.session_id().await);
    let right = |name: &str, is_allowed| (room.clone(), m.users[name].to_string(), is_allowed);
    assert_eq!(*m.stage.allowed.lock().unwrap(), [right("ann", true), right("vic", false)]);
}

#[sqlx::test]
async fn a_claim_that_the_server_refuses_is_given_back(pool: PgPool) {
    let m = Meeting::new(pool.clone()).await;
    m.join("ann").await;
    let app = app(pool).await;
    let path = format!("/api/meetings/{}/screen", m.id);
    let unavailable = (StatusCode::BAD_GATEWAY, json!({ "error": "stage_unavailable" }));
    assert_eq!(send(&app, "PUT", &path, "ann", json!({})).await, unavailable);
    assert_eq!(m.session("ann").await["screen_id"], json!(null));
    m.done("PUT", "/screen", "ann", json!({})).await;
    assert_eq!(send(&app, "DELETE", &path, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
    assert!(app.wake.notified().now_or_never().is_some());
}

#[sqlx::test]
async fn only_the_host_decides_in_a_session(pool: PgPool) {
    let m = Meeting::new(pool).await;
    m.join("bob").await;
    let bob = m.users["bob"];
    let decisions = [
        ("PATCH", "/session".to_owned(), json!({ "is_locked": true })),
        ("PATCH", "/session".into(), json!({ "host_id": bob })),
        ("DELETE", "/session".into(), json!({})),
        ("DELETE", format!("/people/{bob}"), json!({})),
        ("POST", format!("/people/{bob}/mute"), json!({})),
    ];
    for (method, suffix, body) in &decisions {
        for name in ["ann", "adm", "vic"] {
            m.refused(method, suffix, name, body.clone(), "not_in_meeting").await;
        }
    }
    m.refused("GET", "/session", "vic", json!({}), "not_in_meeting").await;
    for name in ["ann", "adm", "vic"] {
        m.join(name).await;
    }
    for (method, suffix, body) in &decisions {
        for name in ["adm", "vic", "bob"] {
            m.refused(method, suffix, name, body.clone(), "forbidden").await;
        }
    }

    // Only the microphone, not the sound of a screen
    let mute = |name: &str| format!("/people/{}/mute", m.users[name]);
    m.done("POST", &mute("vic"), "ann", json!({})).await;
    assert_eq!(*m.calls.lock().unwrap(), ["ListParticipants", "MutePublishedTrack"]);
    m.refused("POST", &mute("bob"), "ann", json!({}), "no_microphone").await;
    m.refused("POST", &format!("/people/{}/mute", Uuid::new_v4()), "ann", json!({}), "not_in_meeting").await;
    assert_eq!(m.log().await.last(), Some(&json!(["ann", "mute", "vic"])));
    m.done("DELETE", "/session", "ann", json!({})).await;
}

/// Counts the queries of this thread.
struct Queries(Arc<Mutex<usize>>);

impl<S: tracing::Subscriber> Layer<S> for Queries {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if event.metadata().target() == "sqlx::query" {
            *self.0.lock().unwrap() += 1;
        }
    }
}

#[sqlx::test]
async fn a_round_takes_a_fixed_number_of_queries(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    let queries = Arc::new(Mutex::new(0));
    // With only one subscriber, tracing would ask the threads of other tests, which have none, what to log
    let _second = tracing::Dispatch::new(tracing_subscriber::registry());
    let _counting = tracing::subscriber::set_default(tracing_subscriber::registry().with(Queries(queries.clone())));
    let mut counts = vec![];
    for meetings in 0..4 {
        if meetings > 0 {
            let (_, created) = send(&m.app, "POST", "/api/meetings", "ann", json!({ "name": "a" })).await;
            m.id = created["id"].as_str().unwrap().parse().unwrap();
            m.join("ann").await;
            m.join("vic").await;
        }
        *queries.lock().unwrap() = 0;
        m.round().await;
        counts.push(*queries.lock().unwrap());
    }
    assert!(counts[0] > 0);
    assert_eq!(counts[1..], [counts[0] + 1; 3], "one more to record who is seen");
}
