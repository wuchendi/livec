//! The public API and the internal endpoints, and what happens around every request.

use std::{
    collections::HashMap,
    panic::AssertUnwindSafe,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, FromRequest, Request, State},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::FutureExt;
use tokio::{sync::oneshot, time::timeout};
use tokio_util::task::TaskTracker;
use tracing::{Instrument, Span};

use crate::{
    app::{App, AppState},
    auth,
    error::ApiError,
    kit::client::Client,
    modules::{
        account, audit, broadcast, chat, cover, figure, hook, meeting, notification, playback, recording, report,
        room::{self, Room},
        stage, word,
    },
};

const REQUEST_SECONDS: u64 = 10;
const MAX_BODY: usize = 64 * 1024;
/// The longest list of blocked words has about 200 KB.
const MAX_WORDS_BODY: usize = 256 * 1024;
/// The web app shrinks pictures before it sends them.
const MAX_COVER_BODY: usize = 2 * 1024 * 1024;

pub fn public_router(app: Arc<App>) -> Router {
    // Both read the body, so the limit of its size is outside
    let change = |routes: Router<Arc<App>>, max_body| {
        let changes = middleware::from_fn_with_state(app.changes.clone(), finish_changes);
        routes.layer(changes).layer(DefaultBodyLimit::max(max_body))
    };
    let routes = Router::new()
        .route("/livez", get(|| async { "ok" }))
        .merge(account::router())
        .merge(audit::router())
        .merge(broadcast::router())
        .merge(chat::router())
        .merge(figure::router())
        .merge(meeting::router(&app))
        .merge(notification::router())
        .merge(playback::router())
        .merge(recording::router())
        .merge(report::router())
        .merge(room::router())
        .merge(stage::router());
    change(routes, MAX_BODY)
        .merge(change(word::router(), MAX_WORDS_BODY))
        .merge(change(cover::router(), MAX_COVER_BODY))
        .with_state(app.clone())
        .layer(middleware::from_fn(limit_time))
        .layer(middleware::from_fn(auth::refuse_other_sites))
        .layer(middleware::from_fn_with_state(app, log_request))
}

/// Endpoints for SRS, LiveKit, the front and Prometheus. They must not be public.
pub fn internal_router(app: Arc<App>) -> Router {
    Router::new()
        .merge(hook::router())
        .merge(notification::internal_router())
        .merge(playback::internal_router())
        .route("/metrics", get(metrics))
        .with_state(app.clone())
        .layer(middleware::from_fn_with_state(app.changes.clone(), finish_changes))
}

async fn metrics(State(app): AppState) -> Result<String, StatusCode> {
    let mut broadcasts = HashMap::new();
    for status in app.store.rooms(usize::MAX, Room::is_active).into_iter().filter_map(|room| room.status) {
        *broadcasts.entry(status).or_default() += 1;
    }
    let online = app.presence.count().values().sum();
    app.metrics.render(&broadcasts, online, app.transcoder.count()).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Covers everything until the response starts, so the chat may stay open longer. A change goes on without its answer.
async fn limit_time(request: Request, next: Next) -> Response {
    let response = timeout(Duration::from_secs(REQUEST_SECONDS), next.run(request)).await;
    response.unwrap_or_else(|_| ApiError::TIMEOUT.into_response())
}

/// Measures every request and writes a line. Successful reads and reports of players come all the time and only show at
/// debug level.
async fn log_request(State(app): AppState, request: Request, next: Next) -> Response {
    let (method, path, start) = (request.method().clone(), request.uri().path().to_owned(), Instant::now());
    let client = Client::of(request.headers());
    let ip = client.ip.map(tracing::field::display);
    // The span adds the id to every line that the request causes
    let span = tracing::error_span!("request", id = client.request_id.map(tracing::field::display));
    let answer = async move {
        let response = next.run(request).await;
        let (status, time) = (response.status(), start.elapsed());
        app.metrics.answered(status, time);
        let ms = u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        if (method == Method::GET || path.ends_with("/playback")) && status.is_success() {
            tracing::debug!(%method, path, status = status.as_u16(), ms, ip, "request");
        } else {
            tracing::info!(%method, path, status = status.as_u16(), ms, ip, "request");
        }
        response
    };
    client.scope(answer.instrument(span)).await
}

/// Runs a request that changes something in a task of its own, so that it finishes without its client.
async fn finish_changes(State(changes): State<TaskTracker>, request: Request, next: Next) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    let (method, path, start) = (request.method().clone(), request.uri().path().to_owned(), Instant::now());
    // The task must not wait for a slow client
    let (parts, body) = request.into_parts();
    let body = match Bytes::from_request(Request::from_parts(parts.clone(), body), &()).await {
        Ok(body) => body,
        Err(refused) => return refused.into_response(),
    };
    let request = Request::from_parts(parts, Body::from(body));

    let (answer, answered) = oneshot::channel();
    let (receipt, received) = oneshot::channel();
    let change = async move {
        let response = AssertUnwindSafe(next.run(request)).catch_unwind().await.unwrap_or_else(|_| {
            tracing::error!(%method, path, "request panicked");
            ApiError::INTERNAL.into_response()
        });
        let (status, ms) = (response.status().as_u16(), u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX));
        // An answer that was sent may still be dropped unread
        if answer.send(response).is_err() || received.await.is_err() {
            let ip = Client::current().ip.map(tracing::field::display);
            tracing::info!(%method, path, status, ms, ip, "request finished without its client");
        }
    };
    changes.spawn(Client::current().scope(change.instrument(Span::current())));
    match answered.await {
        Ok(response) => {
            let _ = receipt.send(());
            response
        }
        Err(_) => ApiError::INTERNAL.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io,
        sync::{Mutex, Once},
    };

    use axum::{body::to_bytes, routing::put};
    use tokio::{spawn, task::yield_now, time::sleep};
    use tower::ServiceExt;
    use uuid::Uuid;

    use super::*;

    static LOG: Mutex<Vec<u8>> = Mutex::new(vec![]);

    struct LogWriter;

    impl io::Write for LogWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            LOG.lock().unwrap().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// The lines of all tests go to `LOG`. Tracing remembers for the whole process whether a log statement has a
    /// subscriber, so there has to be one before any test reaches the middleware.
    fn router(changes: &TaskTracker, routes: Router) -> Router {
        static SUBSCRIBE: Once = Once::new();
        SUBSCRIBE.call_once(|| tracing_subscriber::fmt().with_ansi(false).with_writer(|| LogWriter).init());
        routes.layer(middleware::from_fn_with_state(changes.clone(), finish_changes)).layer(middleware::from_fn(limit_time))
    }

    async fn call(router: Router, method: Method) -> (StatusCode, String) {
        let request = Request::builder().method(method).uri("/").body(Body::empty()).unwrap();
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        (status, String::from_utf8(to_bytes(response.into_body(), 1000).await.unwrap().to_vec()).unwrap())
    }

    /// Routes with a change that takes `seconds`, and whether it has finished.
    fn slow(seconds: u64) -> (Router, Arc<Mutex<bool>>) {
        let finished = Arc::new(Mutex::new(false));
        let done = finished.clone();
        let handler = async move || {
            sleep(Duration::from_secs(seconds)).await;
            *done.lock().unwrap() = true;
            "done"
        };
        (Router::new().route("/", put(handler)), finished)
    }

    #[tokio::test(start_paused = true)]
    async fn the_time_limit_gives_up_only_the_answer() {
        let changes = TaskTracker::new();
        let (routes, finished) = slow(REQUEST_SECONDS + 5);
        let (status, body) = call(router(&changes, routes), Method::PUT).await;
        assert_eq!((status, body.as_str()), (StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"timeout"}"#));
        assert!(!*finished.lock().unwrap());
        changes.close();
        changes.wait().await;
        assert!(*finished.lock().unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_ends_after_a_running_change() {
        let changes = TaskTracker::new();
        let (routes, finished) = slow(5);
        let running = spawn(call(router(&changes, routes), Method::PUT));
        yield_now().await;
        yield_now().await;
        changes.close();
        changes.wait().await;
        assert!(*finished.lock().unwrap());
        assert_eq!(running.await.unwrap(), (StatusCode::OK, "done".into()));
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_request_changes_nothing() {
        let changes = TaskTracker::new();
        let (routes, finished) = slow(0);
        let body = Body::from_stream(futures_util::stream::pending::<Result<Bytes, axum::Error>>());
        let response = router(&changes, routes).oneshot(Request::put("/").body(body).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(changes.is_empty() && !*finished.lock().unwrap());
    }

    #[tokio::test]
    async fn a_panic_is_an_internal_error() {
        let handler = async || -> StatusCode { panic!("broken") };
        let answer = call(router(&TaskTracker::new(), Router::new().route("/", put(handler))), Method::PUT).await;
        assert_eq!(answer, (StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"internal"}"#.into()));
    }

    #[tokio::test]
    async fn only_changes_get_a_task_and_all_know_their_client() {
        let changes = TaskTracker::new();
        let tasks = changes.clone();
        let handler = async move || format!("{} {:?}", tasks.len(), Client::current());
        let router = router(&changes, Router::new().route("/", get(handler.clone()).put(handler)));
        let client =
            Client { ip: "192.0.2.1".parse().ok(), user_agent: Some("Browser".into()), request_id: Some(Uuid::new_v4()) };
        for (method, tasks) in [(Method::GET, 0), (Method::HEAD, 0), (Method::PUT, 1)] {
            let (_, body) = client.clone().scope(call(router.clone(), method.clone())).await;
            let expected = if method == Method::HEAD { String::new() } else { format!("{tasks} {client:?}") };
            assert_eq!(body, expected, "{method}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_without_its_client_leaves_a_line() {
        for (id, seconds, lines) in [(1, 1, 0), (2, REQUEST_SECONDS + 5, 1)] {
            let changes = TaskTracker::new();
            let answer = call(router(&changes, slow(seconds).0), Method::PUT);
            answer.instrument(tracing::error_span!("request", id)).await;
            changes.close();
            changes.wait().await;
            let log = String::from_utf8(LOG.lock().unwrap().clone()).unwrap();
            let own: Vec<_> = log.lines().filter(|line| line.contains(&format!("request{{id={id}}}"))).collect();
            assert_eq!(own.len(), lines, "{log}");
            for part in ["INFO", "method=PUT", "path=\"/\"", "status=200"] {
                assert!(own.iter().all(|line| line.contains(part)), "{part} is missing in {log}");
            }
        }
    }
}
