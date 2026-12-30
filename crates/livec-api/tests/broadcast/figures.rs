//! Figures of broadcasts.

use super::*;

/// Moves the time at which the latest broadcast went live, so that it is `minutes` long now.
async fn started_ago(store: &Store, broadcast: Uuid, minutes: i32) -> i64 {
    let live_ms = sqlx::query_scalar(
        "UPDATE broadcasts SET live_at = now() - make_interval(mins => $2) WHERE id = $1
         RETURNING (extract(epoch FROM live_at) * 1000)::bigint",
    );
    let live_ms = live_ms.bind(broadcast).bind(minutes).fetch_one(&store.pool).await.unwrap();
    store.refresh().await.unwrap();
    live_ms
}

async fn figures(app: &Arc<App>, room: Uuid, token: &str) -> (StatusCode, Value) {
    send(app, "GET", &format!("/api/rooms/{room}/figures"), token, json!({})).await
}

async fn course(app: &Arc<App>, room: Uuid, broadcast: Uuid, token: &str) -> (StatusCode, Value) {
    send(app, "GET", &format!("/api/rooms/{room}/figures/{broadcast}"), token, json!({})).await
}

#[sqlx::test]
async fn figures_survive_an_interruption_and_a_restart(pool: PgPool) {
    let first = app(pool.clone()).await;
    let ann = add_user(&first, "ann", Role::Streamer).await;
    let (room, broadcast) = add_live(&first.store, ann, Mode::Cohost).await;
    let start = started_ago(&first.store, broadcast, 5).await;
    let count = |store: &Store, people: usize, second: i64| {
        store.count_people(&HashMap::from([(room, people), (Uuid::new_v4(), 50)]), start + second * 1000);
    };

    count(&first.store, 7, 0);
    count(&first.store, 2, 10);
    count(&first.store, 3, 20);
    count(&first.store, 1, 60);
    // 2 * 10 + 3 * 10 in the first minute, 40 in the second
    assert!(first.store.host_lost(broadcast).await.unwrap());
    count(&first.store, 9, 70);
    count(&first.store, 9, 80);
    let key = PublishCredential::Composite("composite");
    assert!(first.store.accept_publisher(room, "d", key).await.unwrap());
    assert!(first.store.picture_seen(broadcast, "d").await.unwrap());
    count(&first.store, 4, 90);
    count(&first.store, 4, 100);
    first.store.store_figures().await;
    // Lost with the crash
    count(&first.store, 100, 110);
    drop(first);

    let second = app(pool).await;
    count(&second.store, 5, 115);
    count(&second.store, 5, 119);
    second.store.store_figures().await;
    count(&second.store, 6, 240);
    assert_eq!(figures(&second, room, "ann").await.1, json!([]), "it goes on");
    assert_eq!(course(&second, room, broadcast, "ann").await.0, StatusCode::NOT_FOUND);
    second.store.end_broadcast(room, &by(ann)).await.unwrap();

    let (_, list) = figures(&second, room, "ann").await;
    let duration = list[0]["duration_ms"].as_i64().unwrap();
    assert!((300_000..330_000).contains(&duration), "{duration}");
    let watched = 1000 * (20 + 30 + 40 + 40 + 20 + 6 * 121);
    let expected = json!({ "id": broadcast, "started_ms": start, "duration_ms": duration, "peak": 9, "watched_ms": watched });
    assert_eq!(list, json!([expected]));
    let mut expected = expected;
    expected["points"] = json!([7, 9, null, null, 6, null]);
    assert_eq!(course(&second, room, broadcast, "ann").await, (StatusCode::OK, expected));
}

#[sqlx::test]
async fn figures_are_kept_when_they_cannot_be_stored(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let (room, broadcast) = add_live(&app.store, ann, Mode::Standard).await;
    let start = started_ago(&app.store, broadcast, 0).await;
    let count = |people, second: i64| app.store.count_people(&HashMap::from([(room, people)]), start + second * 1000);
    count(3, 0);
    sqlx::query("ALTER TABLE broadcast_minutes RENAME TO hidden").execute(&app.store.pool).await.unwrap();
    app.store.store_figures().await;
    sqlx::query("ALTER TABLE hidden RENAME TO broadcast_minutes").execute(&app.store.pool).await.unwrap();
    count(2, 5);
    app.store.end_broadcast(room, &by(ann)).await.unwrap();
    let list = figures(&app, room, "ann").await.1;
    assert_eq!((&list[0]["peak"], &list[0]["watched_ms"]), (&json!(3), &json!(10_000)));
}

#[sqlx::test]
async fn hosts_see_the_figures_of_their_rooms(pool: PgPool) {
    let app = app(pool).await;
    let store = &app.store;
    let (ann, bob) = (add_user(&app, "ann", Role::Streamer).await, add_user(&app, "bob", Role::Streamer).await);
    add_user(&app, "vic", Role::Viewer).await;
    add_user(&app, "adm", Role::Admin).await;
    let (room, first) = add_live(store, ann, Mode::Standard).await;
    store.end_broadcast(room, &by(ann)).await.unwrap();
    // Nobody saw this one
    store.create_broadcast(room, None).await.unwrap().unwrap();
    store.end_broadcast(room, &by(ann)).await.unwrap();
    let second = store.create_broadcast(room, None).await.unwrap().unwrap();
    store.set_composite_key(second, "composite").await.unwrap();
    assert!(store.accept_publisher(room, "c", PublishCredential::Composite("composite")).await.unwrap());
    assert!(store.picture_seen(second, "c").await.unwrap());
    store.end_broadcast(room, &by(ann)).await.unwrap();
    let (other, foreign) = add_live(store, bob, Mode::Standard).await;
    store.end_broadcast(other, &by(bob)).await.unwrap();

    for token in ["ann", "adm"] {
        let list = figures(&app, room, token).await.1;
        let ids: Vec<_> = list.as_array().unwrap().iter().map(|broadcast| broadcast["id"].clone()).collect();
        assert_eq!(ids, [json!(second), json!(first)], "{token}, latest first");
        assert_eq!(course(&app, room, first, token).await.0, StatusCode::OK);
        let unknown = (StatusCode::NOT_FOUND, json!({ "error": "broadcast_not_found" }));
        assert_eq!(course(&app, room, foreign, token).await, unknown, "of another room");
    }
    for (token, status) in [("", StatusCode::UNAUTHORIZED), ("vic", StatusCode::FORBIDDEN), ("bob", StatusCode::FORBIDDEN)] {
        assert_eq!(figures(&app, room, token).await.0, status, "{token}");
        assert_eq!(course(&app, room, first, token).await.0, status, "{token}");
    }
}

#[sqlx::test]
async fn the_rest_is_stored_when_the_service_stops(pool: PgPool) {
    let app = app(pool).await;
    let ann = add_user(&app, "ann", Role::Streamer).await;
    let (room, _) = add_live(&app.store, ann, Mode::Standard).await;
    let _guest = follow_as_guest(&app, room, "0123456789abcdef0123456789abcdef", "192.0.2.1").await;
    let _owner = Follower::new(&app, &format!("/api/rooms/{room}"), "ann").await;
    app.stop.cancel();
    timeout(Duration::from_secs(5), figure::run(&app)).await.unwrap();
    let peak: i32 = sqlx::query_scalar("SELECT peak FROM broadcast_minutes").fetch_one(&app.store.pool).await.unwrap();
    assert_eq!(peak, 1, "without the owner");
}
