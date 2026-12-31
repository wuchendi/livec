//! People without an account in meetings: what they may do there, and that they are nobody everywhere else.

use super::{meetings::Meeting, *};

/// A person who opened the link without an account.
struct Guest {
    id: String,
    cookie: String,
}

/// Sends a request with these cookies; gives the status, the body and the cookie that was set.
async fn ask(m: &Meeting, method: &str, path: &str, cookies: &str, body: Value) -> (StatusCode, Value, Option<String>) {
    ask_from(m, "192.0.2.1", method, path, cookies, body).await
}

async fn ask_from(
    m: &Meeting,
    ip: &str,
    method: &str,
    path: &str,
    cookies: &str,
    body: Value,
) -> (StatusCode, Value, Option<String>) {
    let request = request(method, path, "").header("cookie", cookies).header("x-real-ip", ip);
    let response = public_router(m.app.clone()).oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap();
    let cookie = response.headers().get("set-cookie").map(|cookie| cookie.to_str().unwrap().to_owned());
    let (status, bytes) = (response.status(), to_bytes(response.into_body(), 100_000).await.unwrap());
    (status, serde_json::from_slice(&bytes).unwrap_or_default(), cookie)
}

async fn name_guest(m: &Meeting, name: &str) -> Guest {
    let path = format!("/api/meetings/{}/guest", m.id);
    let (status, body, cookie) = ask(m, "POST", &path, "", json!({ "name": name })).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let cookie = cookie.unwrap();
    assert!(cookie.ends_with("; Path=/; HttpOnly; Secure; SameSite=Lax"));
    let cookie = cookie.split_once(';').unwrap().0.to_owned();
    let id = detail(m, &cookie).await["me"]["id"].as_str().unwrap().to_owned();
    Guest { id, cookie }
}

async fn detail(m: &Meeting, cookies: &str) -> Value {
    ask(m, "GET", &format!("/api/meetings/{}", m.id), cookies, json!({})).await.1
}

async fn call(m: &Meeting, guest: &Guest, method: &str, suffix: &str, body: Value) -> (StatusCode, Value) {
    let (status, body, _) = ask(m, method, &format!("/api/meetings/{}{suffix}", m.id), &guest.cookie, body).await;
    (status, body)
}

async fn done(m: &Meeting, guest: &Guest, method: &str, suffix: &str, body: Value) {
    assert_eq!(call(m, guest, method, suffix, body).await.0, StatusCode::NO_CONTENT, "{method} {suffix}");
}

async fn join(m: &Meeting, guest: &Guest) {
    let (status, body) = call(m, guest, "POST", "/stay", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test]
async fn a_name_is_enough_to_join(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let words = json!({ "words": ["forbidden"] });
    assert!(send(&m.app, "PUT", "/api/blocked-words", "adm", words).await.0.is_success());
    m.done("PATCH", "", "ann", json!({ "password": "open sesame" })).await;
    let nobody = detail(&m, "").await;
    assert_eq!((&nobody["name"], &nobody["me"], &nobody["needs_password"]), (&json!("plans"), &json!(null), &json!(true)));

    let path = format!("/api/meetings/{}/guest", m.id);
    let long = "长".repeat(21);
    for (name, code) in [
        (" ", "invalid_guest_name"),
        (&*long, "invalid_guest_name"),
        ("a\nb", "invalid_guest_name"),
        ("For Bidden", "blocked_word"),
    ] {
        assert_eq!(ask(&m, "POST", &path, "", json!({ "name": name })).await.1, json!({ "error": code }));
    }
    let missing = format!("/api/meetings/{}/guest", Uuid::new_v4());
    assert_eq!(ask(&m, "POST", &missing, "", json!({ "name": "a" })).await.1, json!({ "error": "meeting_not_found" }));

    let li = name_guest(&m, " 小李 ").await;
    let found = detail(&m, &li.cookie).await;
    let me = json!({ "id": li.id, "username": "访客 小李", "role": "guest" });
    assert_eq!((&found["me"], &found["can_manage"], &found["needs_password"]), (&me, &json!(false), &json!(true)));
    assert_eq!(call(&m, &li, "POST", "/stay", json!({})).await.1, json!({ "error": "meeting_password" }));
    let enter = json!({ "password": "open sesame" });
    let (_, _, pass) = ask(&m, "POST", &format!("/api/meetings/{}/enter", m.id), &li.cookie, enter).await;
    let li = Guest { cookie: format!("{}; {}", li.cookie, pass.unwrap().split_once(';').unwrap().0), ..li };
    join(&m, &li).await;
    join(&m, &li).await;
    m.join("ann").await;
    m.done("PATCH", "", "ann", json!({ "password": null })).await;
    let other = name_guest(&m, "小李").await;
    join(&m, &other).await;
    assert_eq!(m.people("ann").await, ("ann".into(), vec!["访客 小李".into(), "ann".into(), "访客 小李".into()]));
    let people = m.session("ann").await["people"].clone();
    let guests: Vec<_> = people.as_array().unwrap().iter().map(|person| person["is_guest"].clone()).collect();
    assert_eq!(guests, [true, false, true]);

    done(&m, &li, "POST", "/messages", json!({ "text": "hi" })).await;
    done(&m, &li, "POST", "/reports", json!({ "user": other.id, "reason": "spam" })).await;
    done(&m, &li, "PUT", "/screen", json!({})).await;
    done(&m, &li, "DELETE", "/screen", json!({})).await;
    m.done("PUT", &format!("/mutes/{}", li.id), "ann", json!({})).await;
    assert_eq!(call(&m, &li, "POST", "/messages", json!({ "text": "hi" })).await.1, json!({ "error": "muted" }));
    let (_, reports) = send(&m.app, "GET", "/api/reports", "adm", json!({})).await;
    let report = &reports["items"][0];
    assert_eq!((&report["reporter"], &report["username"]), (&json!("访客 小李"), &json!("访客 小李")));

    m.done("DELETE", &format!("/people/{}", li.id), "ann", json!({})).await;
    assert_eq!(call(&m, &li, "POST", "/stay", json!({})).await.1, json!({ "error": "meeting_removed" }));
    m.done("PATCH", "/session", "ann", json!({ "is_locked": true })).await;
    let late = name_guest(&m, "late").await;
    assert_eq!(call(&m, &late, "POST", "/stay", json!({})).await.1, json!({ "error": "meeting_locked" }));

    let (entries, _) = m.app.store.audit_log(1, Some("meeting"), Some("访客")).await.unwrap();
    let joined = entries.iter().find(|entry| entry.action == "meeting.join").unwrap();
    assert_eq!((joined.actor.as_deref(), joined.actor_role), (Some("访客 小李"), Some(Role::Guest)));
    assert_eq!(joined.ip.as_deref(), Some("192.0.2.1"));
}

#[sqlx::test]
async fn signed_in_people_become_host_first(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let (first, second) = (name_guest(&m, "a").await, name_guest(&m, "b").await);
    join(&m, &first).await;
    join(&m, &second).await;
    let host = async || call(&m, &second, "GET", "/session", json!({})).await.1["host_id"].take();
    assert_eq!(host().await, json!(first.id), "guests may come first");
    m.join("vic").await;
    assert_eq!(host().await, json!(first.id));
    m.join("ann").await;
    assert_eq!(host().await, json!(m.users["ann"]));
    m.done("DELETE", "/stay", "ann", json!({})).await;
    assert_eq!(host().await, json!(m.users["vic"]));
    m.done("DELETE", "/stay", "vic", json!({})).await;
    assert_eq!(host().await, json!(first.id));
    done(&m, &first, "DELETE", "/session", json!({})).await;
    assert!(!m.is_open().await);
}

/// Methods and paths of all routes of the public interface, as they stand in the code.
fn routes() -> Vec<(String, String)> {
    let mut routes = vec![];
    for module in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/modules")).unwrap() {
        let Ok(code) = std::fs::read_to_string(module.unwrap().path().join("mod.rs")) else { continue };
        for route in code.split(".route(").skip(1) {
            let Some((path, rest)) = route.split_once('"').and_then(|(_, rest)| rest.split_once('"')) else { continue };
            let handlers = rest.split("\n        .").next().and_then(|rest| rest.split("\n}").next()).unwrap();
            let methods = ["get", "post", "put", "patch", "delete"].into_iter().filter(|method| {
                handlers
                    .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '(')
                    .any(|part| part.starts_with(&format!("{method}(")))
            });
            routes.extend(methods.map(|method| (method.to_uppercase(), path.to_owned())));
        }
    }
    routes
}

#[sqlx::test]
async fn a_guest_is_nobody_outside_the_meeting(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let room = m.app.store.create_room(m.users["ann"], "a", Mode::Standard, "", None).await.unwrap();
    let (_, other) = send(&m.app, "POST", "/api/meetings", "ann", json!({ "name": "other" })).await;
    let guest = name_guest(&m, "a").await;
    join(&m, &guest).await;
    // Also when somebody puts the secret where the session of a user belongs, or where that of another meeting does
    let secret = guest.cookie.split_once('=').unwrap().1;
    let other = other["id"].as_str().unwrap();
    let elsewhere = guest.cookie.replace(&m.id.to_string(), other);
    let cookies = format!("{}; __Host-livec={secret}; {elsewhere}", guest.cookie);

    let own = format!("/api/meetings/{}", m.id);
    let person = Uuid::new_v4().to_string();
    let body = json!({
        "name": "x", "password": "long password", "username": "x", "role": "viewer", "text": "x", "reason": "x", "words": [],
        "current": "x", "new": "x", "mode": "standard"
    });
    let (mut meeting_routes, mut other_routes) = (0, 0);
    for (method, route) in routes() {
        let fill = |id: &str| {
            let path = route.replacen("{id}", id, 1);
            path.split('/').map(|part| if part.starts_with('{') { &*person } else { part }).collect::<Vec<_>>().join("/")
        };
        let mut paths = vec![];
        if route.starts_with("/api/meetings/{id}") {
            paths.push(fill(other));
            // The meeting itself belongs to users
            if route == "/api/meetings/{id}" && method != "GET" {
                paths.push(own.clone());
            }
            meeting_routes += 1;
        } else if route.starts_with("/api/") {
            paths.push(fill(&room.to_string()));
            other_routes += 1;
        }
        for path in paths {
            let nobody = ask_from(&m, "192.0.2.7", &method, &path, "", body.clone()).await;
            let found = ask_from(&m, "192.0.2.8", &method, &path, &cookies, body.clone()).await;
            assert_eq!((found.0, &found.1), (nobody.0, &nobody.1), "{method} {path}");
        }
    }
    assert!(meeting_routes >= 21 && other_routes >= 60, "{meeting_routes} and {other_routes} routes");
    let owner: Option<Uuid> = sqlx::query_scalar("SELECT owner_id FROM rooms").fetch_one(&m.app.store.pool).await.unwrap();
    assert_eq!(owner, Some(m.users["ann"]));
}

#[sqlx::test]
async fn guests_are_not_accounts(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let guest = name_guest(&m, "a").await;
    let (_, users) = send(&m.app, "GET", "/api/users", "adm", json!({})).await;
    assert_eq!(users.as_array().unwrap().len(), 4);
    assert_eq!(sign_in(&m.app, "访客 a", "password").await, Err(json!("wrong_login")));
    let path = format!("/api/users/{}", guest.id);
    for change in [json!({ "role": "admin" }), json!({ "password": "a long password" })] {
        assert_eq!(send(&m.app, "PATCH", &path, "adm", change).await.0, StatusCode::NOT_FOUND);
    }
    let new = json!({ "username": "x", "password": "a long password", "role": "guest" });
    assert_eq!(send(&m.app, "POST", "/api/users", "adm", new).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    // An admin can still act on a report
    join(&m, &guest).await;
    assert_eq!(send(&m.app, "PUT", &format!("{path}/ban"), "adm", json!({})).await.0, StatusCode::NO_CONTENT);
    assert!(m.session_is_empty().await);
    assert_eq!(call(&m, &guest, "POST", "/stay", json!({})).await.0, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn guests_are_deleted_a_day_after_the_session(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let (there, gone, idle) = (name_guest(&m, "there").await, name_guest(&m, "gone").await, name_guest(&m, "idle").await);
    join(&m, &there).await;
    join(&m, &gone).await;
    done(&m, &gone, "POST", "/messages", json!({ "text": "hi" })).await;
    done(&m, &gone, "DELETE", "/stay", json!({})).await;
    let age = async |hours: i32| {
        for sql in [
            "UPDATE users SET created_at = created_at - make_interval(hours => $1) WHERE role = 'guest'",
            "UPDATE meeting_sessions SET ended_at = ended_at - make_interval(hours => $1)",
        ] {
            sqlx::query(sql).bind(hours).execute(&m.app.store.pool).await.unwrap();
        }
        m.app.store.delete_old_guests().await.unwrap();
        let sql = "SELECT username FROM users WHERE role = 'guest' ORDER BY username";
        sqlx::query_scalar::<_, String>(sql).fetch_all(&m.app.store.pool).await.unwrap()
    };
    assert_eq!(age(23).await.len(), 3);
    assert_eq!(age(2).await, ["访客 gone", "访客 there"], "their session goes on");
    assert_eq!(detail(&m, &idle.cookie).await["me"], json!(null));
    done(&m, &there, "DELETE", "/session", json!({})).await;
    assert_eq!(age(23).await.len(), 2);
    assert!(age(2).await.is_empty());
    let (users, _) = m.app.store.audit_log(1, Some("meeting"), Some("访客 gone")).await.unwrap();
    assert!(!users.is_empty());
    assert_eq!(m.app.store.users().await.unwrap().len(), 4);
}

#[sqlx::test]
async fn new_guests_are_limited_by_network(pool: PgPool) {
    let m = Meeting::new(pool).await;
    let path = format!("/api/meetings/{}/guest", m.id);
    let create = async |ip: &str| ask_from(&m, ip, "POST", &path, "", json!({ "name": "a" })).await.1;
    for _ in 0..30 {
        assert_eq!(create("192.0.2.9").await, json!(null));
    }
    assert_eq!(create("192.0.2.9").await, json!({ "error": "too_many_requests" }));
    assert_eq!(create("192.0.2.1").await, json!(null));
}
