//! Blocked words, and reports to the admins.

use super::*;

const WORDS: &str = "/api/blocked-words";
const REPORTS: &str = "/api/reports";

fn refused(status: StatusCode, code: &str) -> (StatusCode, Value) {
    (status, json!({ "error": code }))
}

fn blocked() -> (StatusCode, Value) {
    refused(StatusCode::UNPROCESSABLE_ENTITY, "blocked_word")
}

async fn block(app: &Arc<App>, words: &[&str]) {
    let answer = send(app, "PUT", WORDS, "adm", json!({ "words": words })).await;
    assert_eq!(answer, (StatusCode::NO_CONTENT, Value::Null));
}

/// Signs in an admin, a streamer with an open room, and a viewer. Gives the streamer, the viewer and the room.
async fn site(app: &Arc<App>) -> (Uuid, Uuid, Uuid) {
    add_user(app, "adm", Role::Admin).await;
    let ann = add_user(app, "ann", Role::Streamer).await;
    let vic = add_user(app, "vic", Role::Viewer).await;
    let room = app.store.create_room(ann, "show", Mode::Standard, "", None).await.unwrap();
    (ann, vic, room)
}

async fn post_message(app: &Arc<App>, room: Uuid, token: &str, text: &str) -> (StatusCode, Value) {
    send(app, "POST", &format!("/api/rooms/{room}/messages"), token, json!({ "text": text })).await
}

/// Writes a message and gives its id.
async fn message(app: &Arc<App>, room: Uuid, token: &str, text: &str) -> i64 {
    assert_eq!(post_message(app, room, token, text).await.0, StatusCode::NO_CONTENT);
    app.store.messages(room).await.unwrap().last().unwrap().id
}

async fn report(app: &Arc<App>, room: Uuid, token: &str, body: Value) -> (StatusCode, Value) {
    send(app, "POST", &format!("/api/rooms/{room}/reports"), token, body).await
}

/// The reports on the first page that fit the query.
async fn reports(app: &Arc<App>, query: &str) -> Vec<Value> {
    let (status, body) = send(app, "GET", &format!("{REPORTS}?{query}"), "adm", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    body["items"].as_array().unwrap().clone()
}

#[sqlx::test]
async fn admins_keep_the_list_of_words(pool: PgPool) {
    let app = app(pool).await;
    site(&app).await;
    let list = async || send(&app, "GET", WORDS, "adm", json!({})).await.1;
    assert_eq!(list().await, json!({ "words": [] }));
    block(&app, &[" Bad ", "坏话", "ｗｉｄｅ"]).await;
    assert_eq!(list().await, json!({ "words": ["Bad", "坏话", "ｗｉｄｅ"] }));
    block(&app, &["坏话", "new", "Bad"]).await;
    block(&app, &["Bad", "new", "坏话"]).await;

    let long = "x".repeat(51);
    let many: Vec<String> = (0..1001).map(|number| format!("w{number}")).collect();
    for words in [json!([""]), json!(["  "]), json!(["\u{200b}\u{ad}"]), json!([long]), json!(["Bad", "ｂ a d"]), json!(many)] {
        let answer = send(&app, "PUT", WORDS, "adm", json!({ "words": words })).await;
        assert_eq!(answer, refused(StatusCode::UNPROCESSABLE_ENTITY, "invalid_words"), "{words}");
    }
    assert_eq!(list().await, json!({ "words": ["Bad", "new", "坏话"] }));

    let entries = audit(&app.store, &["actor", "action", "detail"]).await;
    let expected = [
        json!(["adm", "word.update", { "added": ["Bad", "坏话", "ｗｉｄｅ"], "removed": [] }]),
        json!(["adm", "word.update", { "added": ["new"], "removed": ["ｗｉｄｅ"] }]),
    ];
    assert_eq!(entries, expected, "only when something changed");
}

#[sqlx::test]
async fn the_longest_list_fits(pool: PgPool) {
    let app = app(pool).await;
    site(&app).await;
    let words: Vec<String> = (0..1000).map(|number| format!("{number:04}{}", "𠮷".repeat(46))).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    block(&app, &words).await;
    let body = json!({ "words": ["x".repeat(300_000)] });
    assert_eq!(send(&app, "PUT", WORDS, "adm", body).await.0, StatusCode::PAYLOAD_TOO_LARGE);
}

#[sqlx::test]
async fn no_text_has_a_blocked_word(pool: PgPool) {
    let app = app(pool).await;
    let (_, _, id) = site(&app).await;
    let room = format!("/api/rooms/{id}");
    block(&app, &["Bad Word"]).await;
    let (_, before) = app.store.audit_log(1, None, None).await.unwrap();

    for token in ["vic", "ann", "adm"] {
        assert_eq!(post_message(&app, id, token, "so ＢＡＤ w\u{200b}o r d!").await, blocked(), "{token}");
    }
    for token in ["ann", "adm"] {
        for (method, path, body) in [
            ("POST", "/api/rooms", json!({ "name": "my badword", "mode": "standard" })),
            ("POST", "/api/rooms", json!({ "name": "a", "mode": "standard", "description": "b\na d word" })),
            ("PATCH", &room, json!({ "name": "BADWORD" })),
            ("PATCH", &room, json!({ "name": "fine", "description": "bad\u{ad}word" })),
        ] {
            assert_eq!(send(&app, method, path, token, body.clone()).await, blocked(), "{token} {body}");
        }
    }

    assert_eq!(app.store.audit_log(1, None, None).await.unwrap().1, before, "no entry");
    assert!(app.store.messages(id).await.unwrap().is_empty());
    assert_eq!(app.store.rooms(usize::MAX, |_| true).len(), 1);
    assert_eq!(app.store.room(id).unwrap().name, "show");
}

#[sqlx::test]
async fn a_new_list_applies_at_once(pool: PgPool) {
    let app = app(pool.clone()).await;
    let (_, _, id) = site(&app).await;
    let room = format!("/api/rooms/{id}");
    assert_eq!(post_message(&app, id, "vic", "tea").await.0, StatusCode::NO_CONTENT);
    block(&app, &["tea", "show"]).await;
    assert_eq!(post_message(&app, id, "vic", "tea").await, blocked());
    // Texts from before stay, and do not hinder other changes
    assert_eq!(send(&app, "PATCH", &room, "ann", json!({ "description": "x" })).await.0, StatusCode::NO_CONTENT);
    // Also after a restart
    let restarted = super::app(pool).await;
    assert_eq!(post_message(&restarted, id, "vic", "tea").await, blocked());
    block(&app, &["show"]).await;
    assert_eq!(post_message(&app, id, "vic", "tea").await.0, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn a_refused_message_uses_no_pause_but_counts_for_the_limit(pool: PgPool) {
    let app = app(pool).await;
    let (_, _, id) = site(&app).await;
    block(&app, &["bad"]).await;
    let pause = json!({ "chat_pause_seconds": 300 });
    assert_eq!(send(&app, "PATCH", &format!("/api/rooms/{id}"), "ann", pause).await.0, StatusCode::NO_CONTENT);
    for _ in 0..3 {
        assert_eq!(post_message(&app, id, "vic", "bad").await, blocked());
    }
    assert_eq!(post_message(&app, id, "vic", "good").await.0, StatusCode::NO_CONTENT);
    assert_eq!(post_message(&app, id, "vic", "good").await.1, json!({ "error": "chat_pause" }));
    assert_eq!(post_message(&app, id, "vic", "bad").await, blocked());
    assert_eq!(post_message(&app, id, "vic", "bad").await.1, json!({ "error": "too_many_messages" }));
}

#[sqlx::test]
async fn a_room_a_message_and_a_person_can_be_reported(pool: PgPool) {
    let app = app(pool).await;
    let (_, vic, room) = site(&app).await;
    add_user(&app, "eve", Role::Viewer).await;
    let id = message(&app, room, "vic", "rude").await;
    let mut notices = app.store.notices();
    let done = (StatusCode::NO_CONTENT, Value::Null);
    assert_eq!(report(&app, room, "eve", json!({ "reason": " ads " })).await, done);
    assert_eq!(report(&app, room, "eve", json!({ "message": id, "reason": "insult" })).await, done);
    assert_eq!(report(&app, room, "eve", json!({ "user": vic, "reason": "spam" })).await, done);

    let (_, body) = send(&app, "GET", &format!("{REPORTS}?is_settled=false&page=1"), "adm", json!({})).await;
    assert_eq!((&body["total"], &body["page_size"]), (&json!(3), &json!(20)));
    let fields = ["kind", "room_id", "room", "user_id", "username", "message_id", "message", "reporter", "reason", "outcome"];
    let items = body["items"].as_array().unwrap().iter();
    let shown: Vec<Value> = items.map(|item| fields.iter().map(|field| item[field].clone()).collect()).collect();
    let expected = json!([
        ["user", room, "show", vic, "vic", null, null, "eve", "spam", null],
        ["message", room, "show", vic, "vic", id, "rude", "eve", "insult", null],
        ["room", room, "show", null, null, null, null, "eve", "ads", null],
    ]);
    assert_eq!(json!(shown), expected);
    assert_eq!(reports(&app, "page=2").await, [json!(null); 0]);

    for text in ["show，举报房间：ads", "show，举报消息：insult", "show，举报用户：spam"] {
        let notice = serde_json::to_value(notices.try_recv().unwrap()).unwrap();
        assert_eq!((&notice["event"], &notice["title"]), (&json!("report.create"), &json!("🚩 收到举报")));
        assert_eq!((&notice["text"], &notice["room"]["id"]), (&json!(text), &json!(room)));
        assert!(!notice.to_string().contains("rude"));
    }
    let entries = audit(&app.store, &["actor", "action", "room", "detail"]).await;
    let expected = [
        json!(["eve", "report.create", "show", { "kind": "room", "user": null }]),
        json!(["eve", "report.create", "show", { "kind": "message", "user": "vic" }]),
        json!(["eve", "report.create", "show", { "kind": "user", "user": "vic" }]),
    ];
    assert_eq!(entries, expected);
}

#[sqlx::test]
async fn wrong_reports_are_refused(pool: PgPool) {
    let app = app(pool).await;
    let (ann, vic, room) = site(&app).await;
    let bob = add_user(&app, "bob", Role::Streamer).await;
    let other = app.store.create_room(bob, "other", Mode::Standard, "", None).await.unwrap();
    let id = message(&app, room, "vic", "a").await;
    let live = sqlx::query("INSERT INTO messages (room_id, kind) VALUES ($1, 'live')");
    live.bind(room).execute(&app.store.pool).await.unwrap();
    let mark = app.store.messages(room).await.unwrap().last().unwrap().id;
    let mut notices = app.store.notices();
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    for (token, room, body, expected) in [
        ("", room, json!({ "reason": "a" }), refused(StatusCode::UNAUTHORIZED, "signed_out")),
        ("ann", Uuid::new_v4(), json!({ "reason": "a" }), refused(StatusCode::NOT_FOUND, "room_not_found")),
        ("ann", room, json!({ "message": id, "user": vic, "reason": "a" }), refused(invalid, "invalid_report")),
        ("ann", room, json!({ "reason": "  " }), refused(invalid, "invalid_reason")),
        ("ann", room, json!({ "reason": "x".repeat(201) }), refused(invalid, "invalid_reason")),
        ("ann", other, json!({ "message": id, "reason": "a" }), refused(StatusCode::CONFLICT, "message_gone")),
        ("ann", room, json!({ "message": mark, "reason": "a" }), refused(StatusCode::CONFLICT, "message_gone")),
        ("bob", other, json!({ "user": vic, "reason": "a" }), refused(StatusCode::NOT_FOUND, "user_not_found")),
        ("bob", room, json!({ "user": ann, "reason": "a" }), refused(StatusCode::NOT_FOUND, "user_not_found")),
    ] {
        assert_eq!(report(&app, room, token, body.clone()).await, expected, "{token} {body}");
    }
    assert!(reports(&app, "").await.is_empty());
    assert!(notices.try_recv().is_err());
    assert!(audit(&app.store, &["action"]).await.is_empty());
}

#[sqlx::test]
async fn reports_are_limited_for_each_user(pool: PgPool) {
    let app = app(pool).await;
    let (_, _, room) = site(&app).await;
    let longest = "字".repeat(200);
    for _ in 0..5 {
        assert_eq!(report(&app, room, "vic", json!({ "reason": longest })).await.0, StatusCode::NO_CONTENT);
    }
    let answer = report(&app, room, "vic", json!({ "reason": "a" })).await;
    assert_eq!(answer, refused(StatusCode::TOO_MANY_REQUESTS, "too_many_reports"));
    assert_eq!(report(&app, room, "ann", json!({ "reason": "a" })).await.0, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn admins_settle_a_report_once(pool: PgPool) {
    let app = app(pool).await;
    let (_, vic, room) = site(&app).await;
    message(&app, room, "vic", "rude").await;
    for body in [json!({ "user": vic, "reason": "first" }), json!({ "reason": "second" })] {
        assert_eq!(report(&app, room, "ann", body).await.0, StatusCode::NO_CONTENT);
    }
    let ids: Vec<i64> = reports(&app, "is_settled=false").await.iter().map(|report| report["id"].as_i64().unwrap()).collect();
    let settle = async |id: i64, outcome: &str| {
        send(&app, "POST", &format!("{REPORTS}/{id}/settle"), "adm", json!({ "outcome": outcome })).await
    };
    assert_eq!(settle(ids[1], "ignored").await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(settle(ids[1], "acted").await.0, StatusCode::NO_CONTENT);
    assert_eq!(settle(ids[1], "dismissed").await, refused(StatusCode::CONFLICT, "report_settled"));
    assert_eq!(settle(0, "acted").await, refused(StatusCode::NOT_FOUND, "report_not_found"));

    let open = reports(&app, "is_settled=false").await;
    assert_eq!((open.len(), &open[0]["reason"], &open[0]["settled_ms"]), (1, &json!("second"), &json!(null)));
    let settled = reports(&app, "is_settled=true").await;
    assert_eq!((settled.len(), &settled[0]["reason"]), (1, &json!("first")));
    assert_eq!((&settled[0]["outcome"], &settled[0]["settled_by"]), (&json!("acted"), &json!("adm")));
    assert!(settled[0]["settled_ms"].as_i64() >= settled[0]["at_ms"].as_i64());
    assert_eq!(reports(&app, "").await.len(), 2);

    assert_eq!(settle(ids[0], "dismissed").await.0, StatusCode::NO_CONTENT);
    let entries = audit(&app.store, &["actor", "action", "room", "detail"]).await;
    let expected = [
        json!(["adm", "report.settle", "show", { "kind": "user", "user": "vic", "outcome": "acted" }]),
        json!(["adm", "report.settle", "show", { "kind": "room", "user": null, "outcome": "dismissed" }]),
    ];
    assert!(entries.ends_with(&expected), "{entries:?}");
}

#[sqlx::test]
async fn reports_outlive_what_they_are_about(pool: PgPool) {
    let app = app(pool).await;
    let (_, vic, room) = site(&app).await;
    let id = message(&app, room, "vic", "rude").await;
    add_user(&app, "eve", Role::Viewer).await;
    assert_eq!(report(&app, room, "eve", json!({ "message": id, "reason": "insult" })).await.0, StatusCode::NO_CONTENT);
    let before = reports(&app, "").await.remove(0);
    let eve = before["reporter_id"].as_str().unwrap().parse().unwrap();
    assert!(app.store.delete_message(room, id, None, None).await.unwrap());
    for user in [vic, eve] {
        assert!(app.store.delete_user(user, None).await.unwrap());
    }
    assert_eq!(app.store.delete_room(room, None).await.unwrap(), Changed::Yes);

    let after = reports(&app, "is_settled=false").await.remove(0);
    let mut expected = before;
    (expected["user_id"], expected["reporter_id"]) = (json!(null), json!(null));
    assert_eq!(after, expected);
    let path = format!("{REPORTS}/{}/settle", after["id"]);
    assert_eq!(send(&app, "POST", &path, "adm", json!({ "outcome": "acted" })).await.0, StatusCode::NO_CONTENT);
}
