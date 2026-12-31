//! The chat of a meeting, and reports about it. Its rules are those of rooms, for the people who are there.

use livec_api::modules::chat::Posted;

use super::{meetings::Meeting, *};

impl Meeting {
    async fn follow(&self, name: &str) -> Follower {
        Follower::new(&self.app, &format!("/api/meetings/{}", self.id), name).await
    }

    async fn post(&self, name: &str, text: &str) {
        self.done("POST", "/messages", name, json!({ "text": text })).await;
    }

    /// The texts that somebody gets who connects now.
    async fn history(&self, name: &str) -> Vec<String> {
        let history = self.follow(name).await.next().await;
        assert_eq!(history["type"], "history");
        let messages = history["messages"].as_array().unwrap();
        messages.iter().map(|message| message["text"].as_str().unwrap().to_owned()).collect()
    }

    /// Id of the latest message.
    async fn latest(&self) -> i64 {
        self.app.store.messages(self.session_id().await).await.unwrap().last().unwrap().id
    }

    fn mute_of(&self, name: &str) -> String {
        format!("/mutes/{}", self.users[name])
    }

    async fn report(&self, name: &str, body: Value) {
        self.done("POST", "/reports", name, body).await;
    }

    async fn reports(&self) -> Vec<Value> {
        let (status, body) = send(&self.app, "GET", "/api/reports", "adm", json!({})).await;
        assert_eq!(status, StatusCode::OK);
        body["items"].as_array().unwrap().clone()
    }

    /// Asserts that every request of the chat is refused with the code.
    async fn closed(&self, name: &str, code: &str) {
        for (method, suffix) in [
            ("GET", "/messages".to_owned()),
            ("POST", "/messages".into()),
            ("DELETE", "/messages/1".into()),
            ("GET", "/mutes".into()),
            ("PUT", self.mute_of("bob")),
            ("DELETE", self.mute_of("bob")),
            ("POST", "/reports".into()),
        ] {
            self.refused(method, &suffix, name, json!({ "text": "a", "reason": "a" }), code).await;
        }
    }
}

async fn is_over(follower: &mut Follower) -> bool {
    timeout(Duration::from_secs(5), follower.0.next()).await.unwrap().is_none()
}

#[sqlx::test]
async fn only_people_who_are_there_read_and_write(pool: PgPool) {
    let m = Meeting::new(pool).await;
    m.join("vic").await;
    for name in ["ann", "adm", "bob"] {
        m.closed(name, "not_in_meeting").await;
    }
    m.join("bob").await;
    let mut bob = m.follow("bob").await;
    assert_eq!(bob.next().await, json!({ "type": "history", "messages": [] }));
    m.post("vic", " hi ").await;
    let message = bob.next().await["message"].take();
    assert_eq!(
        (&message["username"], &message["text"], &message["user_id"]),
        (&json!("vic"), &json!("hi"), &json!(m.users["vic"]))
    );

    // Nobody counts as online in a room
    assert!(metrics(&m.app).await.contains("livec_people_online 0\n"));
}

#[sqlx::test]
async fn an_open_chat_ends_with_the_stay(pool: PgPool) {
    let mut m = Meeting::new(pool).await;
    let ways = ["leave", "remove", "ban", "delete user", "lose", "end", "delete"];
    for way in ways {
        let name = way.replace(' ', "-");
        m.add(&name).await;
        let id = m.users[&name];
        m.join("ann").await;
        m.join(&name).await;
        m.show(&["ann", &name]).await;
        let (mut ann, mut lost) = (m.follow("ann").await, m.follow(&name).await);
        ann.next().await;
        lost.next().await;
        let session = m.session_id().await;
        let user = User { id, username: name.clone(), role: Role::Viewer };
        assert!(matches!(m.app.store.post_message(session, &user, "in time").await.unwrap(), Posted::Yes(_)));

        let code = match way {
            "leave" => {
                m.done("DELETE", "/stay", &name, json!({})).await;
                "not_in_meeting"
            }
            "remove" => {
                m.done("DELETE", &format!("/people/{id}"), "ann", json!({})).await;
                "meeting_removed"
            }
            "ban" => {
                assert!(m.app.store.ban_user(id, None).await.unwrap());
                "signed_out"
            }
            "delete user" => {
                assert!(m.app.store.delete_user(id, None).await.unwrap());
                "signed_out"
            }
            "lose" => {
                m.show(&["ann"]).await;
                m.wait(40).await;
                m.round().await;
                "not_in_meeting"
            }
            "end" => {
                m.done("DELETE", "/session", "ann", json!({})).await;
                "meeting_ended"
            }
            _ => {
                m.done("DELETE", "", "ann", json!({})).await;
                "meeting_not_found"
            }
        };
        assert!(is_over(&mut lost).await, "{way}");
        m.closed(&name, code).await;
        // Also when the request passed the first check in time
        assert!(matches!(m.app.store.post_message(session, &user, "late").await.unwrap(), Posted::Closed), "{way}");
        if ["end", "delete"].contains(&way) {
            assert!(is_over(&mut ann).await, "{way}");
        } else {
            m.app.store.chat().send(session, &livec_api::modules::chat::ChatEvent::Delete { id: 7 });
            assert_eq!(ann.next().await, json!({ "type": "delete", "id": 7 }), "{way}");
        }
    }
}

#[sqlx::test]
async fn a_chat_belongs_to_its_session(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "vic"] {
        m.join(name).await;
    }
    m.post("vic", "first").await;
    m.join("bob").await;
    assert_eq!(m.history("bob").await, ["first"], "who comes later reads what was said in this session");
    m.done("PUT", &m.mute_of("vic"), "ann", json!({})).await;
    m.refused("POST", "/messages", "vic", json!({ "text": "a" }), "muted").await;
    let old = m.latest().await;
    m.done("DELETE", "/session", "ann", json!({})).await;

    for name in ["ann", "vic"] {
        m.join(name).await;
    }
    assert!(m.history("vic").await.is_empty());
    assert_eq!(m.call("GET", "/mutes", "ann", json!({})).await.1, json!([]));
    m.post("vic", "second").await;
    m.refused("DELETE", &format!("/messages/{old}"), "ann", json!({}), "message_gone").await;
    m.refused("POST", "/reports", "ann", json!({ "message": old, "reason": "a" }), "message_gone").await;
    m.refused("POST", "/reports", "ann", json!({ "user": m.users["bob"], "reason": "a" }), "user_not_found").await;
}

#[sqlx::test]
async fn a_reconnection_brings_the_missed_messages(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "vic"] {
        m.join(name).await;
    }
    let mut vic = m.follow("vic").await;
    vic.next().await;
    m.post("ann", "heard").await;
    assert_eq!(vic.next().await["message"]["text"], "heard");
    drop(vic);
    m.post("ann", "missed").await;
    // A reload joins again
    m.join("vic").await;
    assert_eq!(m.history("vic").await, ["heard", "missed"]);
}

#[sqlx::test]
async fn the_host_of_the_session_mutes(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "adm", "bob", "vic"] {
        m.join(name).await;
    }
    let vic = m.mute_of("vic");
    let not_host = async |name: &str| {
        for (method, suffix) in [("GET", "/mutes"), ("PUT", &vic), ("DELETE", &vic)] {
            m.refused(method, suffix, name, json!({}), "forbidden").await;
        }
    };
    for name in ["adm", "bob"] {
        not_host(name).await;
    }
    m.done("PUT", &vic, "ann", json!({})).await;
    m.refused("PUT", &format!("/mutes/{}", Uuid::new_v4()), "ann", json!({}), "user_not_found").await;
    m.refused("POST", "/messages", "vic", json!({ "text": "a" }), "muted").await;
    m.done("DELETE", "/stay", "vic", json!({})).await;
    m.join("vic").await;
    m.refused("POST", "/messages", "vic", json!({ "text": "a" }), "muted").await;

    m.done("PATCH", "/session", "ann", json!({ "host_id": m.users["bob"] })).await;
    not_host("ann").await;
    let muted = m.call("GET", "/mutes", "bob", json!({})).await.1;
    assert_eq!(muted, json!([{ "id": m.users["vic"], "username": "vic" }]));
    m.done("DELETE", &vic, "bob", json!({})).await;
    m.refused("DELETE", &vic, "bob", json!({}), "user_not_found").await;
    m.post("vic", "back").await;
    m.done("PUT", &m.mute_of("adm"), "bob", json!({})).await;

    let (entries, _) = m.app.store.audit_log(1, Some("chat"), None).await.unwrap();
    let entry = |e: &livec_api::modules::audit::AuditEntry| {
        json!([e.actor, e.action, e.meeting_id, e.room_id, e.room, e.room_owner, e.detail])
    };
    let entries: Vec<_> = entries.iter().rev().map(entry).collect();
    let expected = json!([
        ["ann", "chat.mute", m.id, null, "plans", "ann", { "user": "vic" }],
        ["bob", "chat.unmute", m.id, null, "plans", "ann", { "user": "vic" }],
        ["bob", "chat.mute", m.id, null, "plans", "ann", { "user": "adm" }],
    ]);
    assert_eq!(json!(entries), expected);
}

#[sqlx::test]
async fn people_take_back_and_the_host_deletes(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "adm", "vic"] {
        m.join(name).await;
    }
    let mut follower = m.follow("adm").await;
    follower.next().await;
    for (author, by, others) in [("vic", "vic", ["adm"].as_slice()), ("vic", "ann", &["adm"]), ("ann", "ann", &["vic", "adm"])] {
        m.post(author, "a").await;
        follower.next().await;
        let id = m.latest().await;
        let message = format!("/messages/{id}");
        for name in others {
            m.refused("DELETE", &message, name, json!({}), "message_gone").await;
        }
        m.done("DELETE", &message, by, json!({})).await;
        assert_eq!(follower.next().await, json!({ "type": "delete", "id": id }));
        m.refused("DELETE", &message, "ann", json!({}), "message_gone").await;
    }
    assert!(m.history("vic").await.is_empty());
}

#[sqlx::test]
async fn the_limits_are_those_of_rooms(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "vic"] {
        m.join(name).await;
    }
    let words = json!({ "words": ["bad"] });
    assert_eq!(send(&m.app, "PUT", "/api/blocked-words", "adm", words).await.0, StatusCode::NO_CONTENT);
    for text in ["  ", &"x".repeat(201)] {
        m.refused("POST", "/messages", "ann", json!({ "text": text }), "invalid_message").await;
    }
    m.refused("POST", "/messages", "ann", json!({ "text": "B A D" }), "blocked_word").await;
    for _ in 0..4 {
        m.post("ann", "good").await;
    }
    m.refused("POST", "/messages", "ann", json!({ "text": "good" }), "too_many_messages").await;
    m.post("vic", "good").await;
    assert_eq!(m.history("vic").await, ["good"; 5]);

    let mut followers = vec![];
    for _ in 0..5 {
        followers.push(m.follow("ann").await);
    }
    m.refused("GET", "/messages", "ann", json!({}), "too_many_connections").await;
    followers.pop();
    m.follow("ann").await;
}

#[sqlx::test]
async fn a_meeting_a_message_and_a_person_can_be_reported(pool: PgPool) {
    let m = Meeting::new(pool).await;
    for name in ["ann", "vic", "bob"] {
        m.join(name).await;
    }
    let (vic, bob) = (m.users["vic"], m.users["bob"]);
    m.post("vic", "rude").await;
    let message = m.latest().await;
    // Has left without a word
    m.done("DELETE", "/stay", "bob", json!({})).await;
    let mut notices = m.app.store.notices();
    for (body, code) in [
        (json!({ "message": message, "user": vic, "reason": "a" }), "invalid_report"),
        (json!({ "reason": " " }), "invalid_reason"),
    ] {
        m.refused("POST", "/reports", "ann", body, code).await;
    }
    m.refused("POST", "/reports", "vic", json!({ "user": m.users["adm"], "reason": "a" }), "user_not_found").await;
    m.report("ann", json!({ "reason": " ads " })).await;
    m.report("ann", json!({ "message": message, "reason": "insult" })).await;
    m.report("ann", json!({ "user": bob, "reason": "spam" })).await;

    let fields = ["kind", "room_id", "meeting_id", "room", "user_id", "username", "message_id", "message", "reporter", "reason"];
    let reports = m.reports().await;
    let shown: Vec<Value> = reports.iter().map(|report| fields.iter().map(|field| report[field].clone()).collect()).collect();
    let expected = json!([
        ["user", null, m.id, "plans", bob, "bob", null, null, "ann", "spam"],
        ["message", null, m.id, "plans", vic, "vic", message, "rude", "ann", "insult"],
        ["meeting", null, m.id, "plans", null, null, null, null, "ann", "ads"],
    ]);
    assert_eq!(json!(shown), expected);
    for text in ["plans，举报会议：ads", "plans，举报消息：insult", "plans，举报用户：spam"] {
        let notice = serde_json::to_value(notices.try_recv().unwrap()).unwrap();
        assert_eq!((&notice["event"], &notice["text"], &notice["room"]), (&json!("report.create"), &json!(text), &json!(null)));
    }
    assert!(notices.try_recv().is_err());

    // The admin was never there
    m.report("ann", json!({ "user": vic, "reason": "again" })).await;
    m.report("ann", json!({ "reason": "again" })).await;
    m.refused("POST", "/reports", "ann", json!({ "reason": "a" }), "too_many_reports").await;
    let settle = format!("/api/reports/{}/settle", reports[1]["id"]);
    assert_eq!(send(&m.app, "PUT", &format!("/api/users/{vic}/ban"), "adm", json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(send(&m.app, "POST", &settle, "adm", json!({ "outcome": "acted" })).await.0, StatusCode::NO_CONTENT);
    assert_eq!(m.people("ann").await.1, ["ann"]);
    let (entries, _) = m.app.store.audit_log(1, Some("report"), None).await.unwrap();
    let last = &entries[0];
    assert_eq!((last.action.as_str(), last.meeting_id, last.room.as_deref()), ("report.settle", Some(m.id), Some("plans")));
    assert_eq!(last.detail, Some(json!({ "kind": "message", "user": "vic", "outcome": "acted" })));
    assert!(entries.iter().all(|entry| entry.meeting_id == Some(m.id) && entry.room_id.is_none()));

    // Reports outlive the meeting
    m.done("DELETE", "", "ann", json!({})).await;
    assert_eq!(m.reports().await[3]["message"], "rude");
}

#[sqlx::test]
async fn messages_go_with_the_retention_period(pool: PgPool) {
    let m = Meeting::new(pool).await;
    m.join("ann").await;
    m.post("ann", "old").await;
    let sql = "UPDATE messages SET created_at = now() - interval '31 days'";
    sqlx::query(sql).execute(&m.app.store.pool).await.unwrap();
    m.post("ann", "new").await;
    m.app.store.delete_old_messages(30).await.unwrap();
    assert_eq!(m.history("ann").await, ["new"]);
}
