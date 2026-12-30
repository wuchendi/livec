//! What users report to the admins.

mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::account::User;
use crate::{
    app::{App, AppState},
    auth::{Admin, Visitor},
    error::ApiError,
};
use repo::{Outcome, PAGE, Settled, Target};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/rooms/{id}/reports", post(create))
        .route("/api/reports", get(list))
        .route("/api/reports/{id}/settle", post(settle))
}

/// About the message or the person, or without both about the room.
#[derive(Deserialize)]
struct NewReport {
    message: Option<i64>,
    user: Option<Uuid>,
    reason: String,
}

async fn create(
    user: User,
    Visitor { room, .. }: Visitor,
    State(app): AppState,
    Json(new): Json<NewReport>,
) -> Result<StatusCode, ApiError> {
    let (target, missing) = match (new.message, new.user) {
        (None, None) => (Target::Room, ApiError::NO_ROOM),
        (Some(message), None) => (Target::Message(message), ApiError::conflict("message_gone")),
        (None, Some(user)) => (Target::User(user), ApiError::NO_USER),
        (Some(_), Some(_)) => return Err(ApiError::invalid("invalid_report")),
    };
    let reason = new.reason.trim();
    if reason.is_empty() || reason.chars().count() > 200 {
        return Err(ApiError::invalid("invalid_reason"));
    }
    if !app.report_limit.allow(user.id) {
        return Err(ApiError::too_many("too_many_reports"));
    }
    if app.store.add_report(room.id, target, reason, &user).await? { Ok(StatusCode::NO_CONTENT) } else { Err(missing) }
}

#[derive(Deserialize)]
struct ReportsQuery {
    #[serde(default)]
    page: u32,
    /// Both kinds when missing.
    is_settled: Option<bool>,
}

async fn list(_: Admin, State(app): AppState, Query(query): Query<ReportsQuery>) -> Result<Json<Value>, ApiError> {
    let (items, total) = app.store.reports(query.page, query.is_settled).await?;
    Ok(Json(json!({ "items": items, "total": total, "page_size": PAGE })))
}

#[derive(Deserialize)]
struct Settlement {
    outcome: Outcome,
}

async fn settle(
    Admin(admin): Admin,
    State(app): AppState,
    Path(id): Path<i64>,
    Json(Settlement { outcome }): Json<Settlement>,
) -> Result<StatusCode, ApiError> {
    match app.store.settle_report(id, outcome, &admin).await? {
        Settled::Yes => Ok(StatusCode::NO_CONTENT),
        Settled::Before => Err(ApiError::conflict("report_settled")),
        Settled::NotFound => Err(ApiError::Refused(StatusCode::NOT_FOUND, "report_not_found")),
    }
}
