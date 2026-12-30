//! Announced broadcasts and the reminder before them.

use super::*;

const MINUTE: i64 = 60_000;

/// Announces a broadcast that starts in some minutes and gives its time.
async fn announce(app: &Arc<App>, room: Uuid, token: &str, minutes: i64, text: &str) -> i64 {
    let at_ms = unix_ms() + minutes * MINUTE;
    let answer = put(app, room, token, json!({ "at_ms": at_ms, "text": text })).await;
    assert_eq!(answer.0, StatusCode::NO_CONTENT, "{}", answer.1);
    at_ms
}

async fn put(app: &Arc<App>, room: Uuid, token: &str, body: Value) -> (StatusCode, Value) {
    send(app, "PUT", &format!("/api/rooms/{room}/announcement"), token, body).await
}

async fn shown(app: &Arc<App>, room: Uuid) -> Value {
    let mut answer = send(app, "GET", &format!("/api/rooms/{room}"), "", json!({})).await.1;
    answer["room"]["announcement"].take()
}

/// Moves the announced times closer, without a change of the announcement.
async fn pass(store: &Store, minutes: i64) {
    sqlx::query("UPDATE rooms SET announced_for = announced_for - $1 * interval '1 minute'")
        .bind(minutes)
        .execute(&store.pool)
        .await
        .unwrap();
    store.refresh().await.unwrap();
}

/// The texts of the reminders that are sent now.
async fn reminders(store: &Store) -> Vec<String> {
    let mut notices = store.notices();
    store.send_reminders().await.unwrap();
    let mut texts = vec![];
    while let Ok(notice) = notices.try_recv() {
        assert_eq!(json!(notice.event), "broadcast.remind");
        texts.push(notice.text);
    }
    texts
}

#[sqlx::test]
async fn hosts_announce_a_broadcast(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    for (name, role) in [("bob", Role::Streamer), ("vic", Role::Viewer), ("adm", Role::Admin)] {
        add_user(&app, name, role).await;
    }
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let path = format!("/api/rooms/{room}/announcement");
    let later = unix_ms() + 60 * MINUTE;
    assert_eq!(shown(&app, room).await, json!(null));

    for (token, status) in [("", StatusCode::UNAUTHORIZED), ("bob", StatusCode::FORBIDDEN), ("vic", StatusCode::FORBIDDEN)] {
        assert_eq!(put(&app, room, token, json!({ "at_ms": later })).await.0, status, "{token}");
        assert_eq!(send(&app, "DELETE", &path, token, json!({})).await.0, status, "{token}");
    }
    let blocked = send(&app, "PUT", "/api/blocked-words", "adm", json!({ "words": ["bad"] })).await.0;
    assert_eq!(blocked, StatusCode::NO_CONTENT);
    let year = 365 * 24 * 60 * MINUTE;
    for (at_ms, text, code) in [
        (unix_ms() - 1, String::new(), "invalid_time"),
        (i64::MIN, String::new(), "invalid_time"),
        (i64::MAX, String::new(), "invalid_time"),
        (unix_ms() + year + MINUTE, String::new(), "invalid_time"),
        (later, "长".repeat(101), "invalid_announcement"),
        (later, "so B A D".into(), "blocked_word"),
    ] {
        let answer = put(&app, room, "ann", json!({ "at_ms": at_ms, "text": text })).await;
        assert_eq!(answer, (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": code })));
    }
    assert_eq!(shown(&app, room).await, json!(null));

    let text = "长".repeat(100);
    let first = json!({ "at_ms": unix_ms() + year - MINUTE, "text": format!(" {text} ") });
    assert_eq!(put(&app, room, "ann", first.clone()).await.0, StatusCode::NO_CONTENT);
    assert_eq!(shown(&app, room).await, json!({ "at_ms": first["at_ms"], "text": text }));
    assert_eq!(put(&app, room, "adm", json!({ "at_ms": later })).await.0, StatusCode::NO_CONTENT);
    let expected = json!({ "at_ms": later, "text": "" });
    assert_eq!(shown(&app, room).await, expected);
    assert_eq!(send(&app, "GET", "/api/rooms", "vic", json!({})).await.1[0]["announcement"], expected);

    for _ in 0..2 {
        assert_eq!(send(&app, "DELETE", &path, "ann", json!({})).await.0, StatusCode::NO_CONTENT);
        assert_eq!(shown(&app, room).await, json!(null));
    }
    let entries = audit(&app.store, &["actor", "action", "detail"]).await;
    let entries: Vec<_> = entries.into_iter().filter(|entry| entry[1].as_str().unwrap().contains("announce")).collect();
    let expected = [
        json!(["ann", "room.announce", { "at_ms": first["at_ms"], "text": text }]),
        json!(["adm", "room.announce", { "at_ms": later, "text": "" }]),
        json!(["ann", "room.unannounce", null]),
    ];
    assert_eq!(entries, expected);
}

#[sqlx::test]
async fn private_rooms_do_not_tell_the_time(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    add_user(&app, "vic", Role::Viewer).await;
    let room = app.store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let edit = RoomEdit { access: Some(Access::Private), ..RoomEdit::default() };
    assert_eq!(app.store.update_room(room, edit, None).await.unwrap(), Changed::Yes);
    let at_ms = announce(&app, room, "ann", 60, "").await;
    for (token, path) in [("vic", "/api/rooms".into()), ("vic", format!("/api/rooms/{room}")), ("", format!("/api/rooms/{room}"))]
    {
        let answer = send(&app, "GET", &path, token, json!({})).await.1;
        assert!(!answer.to_string().contains(&at_ms.to_string()), "{token} {path}: {answer}");
    }
}

#[sqlx::test]
async fn an_announcement_ends_with_its_broadcast_or_an_hour_later(pool: PgPool) {
    let app = app(pool).await;
    let store = &app.store;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    store.set_stream_key(room, "key", None).await.unwrap();
    let start = async || {
        let broadcast = store.create_broadcast(room, None).await.unwrap().unwrap();
        assert!(store.accept_publisher(room, "c", KEY).await.unwrap());
        broadcast
    };

    announce(&app, room, "ann", 62, "").await;
    let test = start().await;
    assert!(store.picture_seen(test, "c").await.unwrap());
    assert!(shown(&app, room).await.is_object(), "after a test more than an hour before");
    store.publisher_lost(room, "c").await.unwrap();
    pass(store, 3).await;
    assert!(store.accept_publisher(room, "c", KEY).await.unwrap());
    assert!(store.picture_seen(test, "c").await.unwrap());
    assert!(shown(&app, room).await.is_object(), "the test only goes on");
    store.end_broadcast(room, &by(ann)).await.unwrap();

    let real = start().await;
    assert!(shown(&app, room).await.is_object(), "without a picture");
    refuse_entries(&store.pool).await;
    assert!(store.picture_seen(real, "c").await.is_err());
    store.refresh().await.unwrap();
    assert!(shown(&app, room).await.is_object(), "in the transaction of the picture");
    allow_entries(&store.pool).await;
    assert!(store.picture_seen(real, "c").await.unwrap());
    assert_eq!(shown(&app, room).await, json!(null));
    store.end_broadcast(room, &by(ann)).await.unwrap();

    announce(&app, room, "ann", 5, "").await;
    pass(store, 64).await;
    assert!(shown(&app, room).await.is_object());
    pass(store, 1).await;
    assert_eq!(shown(&app, room).await, json!(null), "an hour later");
}

#[sqlx::test]
async fn a_reminder_comes_once(pool: PgPool) {
    let app = app(pool.clone()).await;
    let store = &app.store;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let none: [&str; 0] = [];

    let at_ms = announce(&app, room, "ann", 12, "新歌").await;
    assert_eq!(reminders(store).await, none, "too early");
    pass(store, 2).await;
    assert_eq!(reminders(store).await, ["a，还有 10 分钟，新歌"]);
    assert_eq!(reminders(store).await, none);
    let restarted = Store::open(pool.clone()).await.unwrap();
    assert_eq!(reminders(&restarted).await, none, "after a restart");
    assert_eq!(put(&app, room, "ann", json!({ "at_ms": at_ms - 2 * MINUTE, "text": "b" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(reminders(store).await, none, "only the text changed");

    // Two services on one database do not exist, but the database alone must be enough
    announce(&app, room, "ann", 20, "").await;
    pass(store, 13).await;
    let late = Store::open(pool.clone()).await.unwrap();
    assert_eq!(reminders(&late).await, ["a，还有 7 分钟"], "the service was down at the right time");
    assert_eq!(reminders(store).await, none, "the memory copy is old");

    announce(&app, room, "ann", 20, "").await;
    pass(store, 21).await;
    assert_eq!(reminders(store).await, none, "the time has passed");
    announce(&app, room, "ann", 9, "").await;
    assert_eq!(reminders(store).await, none, "announced too late for one");
    announce(&app, room, "ann", 11, "").await;
    pass(store, 1).await;
    assert_eq!(reminders(store).await.len(), 1, "a changed time has its own");
}

#[sqlx::test]
async fn nobody_is_reminded_of_a_running_broadcast_or_a_deleted_room(pool: PgPool) {
    let app = app(pool.clone()).await;
    let store = &app.store;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let room = store.create_room(ann, "a", Mode::Standard, "", None).await.unwrap();
    let deleted = store.create_room(ann, "deleted", Mode::Standard, "", None).await.unwrap();
    // This copy misses the changes below, so its query decides
    announce(&app, room, "ann", 12, "").await;
    announce(&app, deleted, "ann", 12, "").await;
    pass(store, 3).await;
    let old = Store::open(pool).await.unwrap();
    store.create_broadcast(room, None).await.unwrap().unwrap();
    assert_eq!(store.delete_room(deleted, None).await.unwrap(), Changed::Yes);
    assert!(reminders(store).await.is_empty());
    assert!(reminders(&old).await.is_empty());
    store.end_broadcast(room, &by(ann)).await.unwrap();
    assert_eq!(reminders(store).await.len(), 1, "it ended before the time");
}

async fn open_browser(app: &Arc<App>, token: &str) -> Follower {
    let request = request("GET", "/api/notifications/events", token).body(Body::empty()).unwrap();
    let response = public_router(app.clone()).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    Follower(response.into_body().into_data_stream())
}

#[sqlx::test]
async fn browsers_get_each_reminder_once(pool: PgPool) {
    let app = app(pool).await;
    let store = &app.store;
    let (ann, bob) = (add_user(&app, "ann", Role::Streamer).await, add_user(&app, "bob", Role::Streamer).await);
    let adm = add_user(&app, "adm", Role::Admin).await;
    let mut rooms = vec![];
    for (owner, name) in [(ann, "of ann"), (bob, "of bob"), (adm, "of adm")] {
        rooms.push(store.create_room(owner, name, Mode::Standard, "", None).await.unwrap());
    }
    let mut browsers = [open_browser(&app, "ann").await, open_browser(&app, "bob").await, open_browser(&app, "adm").await];
    let remind = async || {
        for room in &rooms {
            announce(&app, *room, "adm", 11, "").await;
        }
        pass(store, 1).await;
        assert_eq!(reminders(store).await.len(), 3);
    };
    let is_silent = |browser: &mut Follower| browser.0.next().now_or_never().is_none();

    // Without a channel, everybody gets only the own one
    remind().await;
    for (browser, name) in browsers.iter_mut().zip(["of ann", "of bob", "of adm"]) {
        let notice = browser.next().await;
        assert_eq!((&notice["event"], &notice["room"]["name"]), (&json!("broadcast.remind"), &json!(name)));
        assert_eq!(notice["title"], "⏰ 直播即将开始");
        assert!(is_silent(browser), "{name}");
    }

    // Starts here, so that it does not send the reminders above through the new channels
    let running = tokio::spawn({
        let app = app.clone();
        async move { notification::run(&app).await }
    });
    for _ in 0..2 {
        let events = ["broadcast.remind", "broadcast.end"];
        let channel = json!({ "kind": "browser", "events": events, "is_active": true });
        assert_eq!(send(&app, "POST", "/api/notifications/channels", "adm", channel).await.0, StatusCode::CREATED);
    }
    remind().await;
    until(&store.pool, "SELECT count(*) = 6 FROM notification_deliveries").await;
    let [of_ann, of_bob, of_adm] = &mut browsers;
    let mut names = vec![];
    for _ in 0..3 {
        names.push(of_adm.next().await["room"]["name"].as_str().unwrap().to_owned());
    }
    names.sort();
    assert_eq!(names, ["of adm", "of ann", "of bob"]);
    assert!(is_silent(of_adm), "two channels, but no reminder twice");
    of_ann.next().await;
    of_bob.next().await;

    // Nothing else is for streamers, not even about own rooms
    let (live, _) = add_live(store, ann, Mode::Standard).await;
    store.end_broadcast(live, &by(ann)).await.unwrap();
    until(&store.pool, "SELECT count(*) = 8 FROM notification_deliveries").await;
    assert_eq!(of_adm.next().await["event"], "broadcast.end");
    assert!(is_silent(of_ann) && is_silent(of_bob));

    // Another role or a ban ends the stream
    store.update_user(adm, Some(Role::Streamer), None, None).await.unwrap();
    store.ban_user(ann, None).await.unwrap();
    for browser in [of_adm, of_ann] {
        assert!(timeout(Duration::from_secs(5), browser.0.next()).await.unwrap().is_none());
    }
    announce(&app, rooms[1], "bob", 11, "").await;
    pass(store, 1).await;
    assert_eq!(reminders(store).await.len(), 1);
    assert_eq!(of_bob.next().await["event"], "broadcast.remind", "others stay");
    app.stop.cancel();
    timeout(Duration::from_secs(1), running).await.unwrap().unwrap();
}
