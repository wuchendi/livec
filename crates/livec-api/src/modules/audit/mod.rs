//! What users did, and what the service did by itself.

mod repo;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    app::{App, AppState},
    auth::Admin,
    error::ApiError,
};
use repo::PAGE;
pub use repo::{AuditEntry, Subject};
pub(crate) use repo::{record, record_by};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/audit", get(list))
}

#[derive(Deserialize)]
struct AuditQuery {
    #[serde(default)]
    page: u32,
    kind: Option<String>,
    search: Option<String>,
}

async fn list(_: Admin, State(app): AppState, Query(query): Query<AuditQuery>) -> Result<Json<Value>, ApiError> {
    let (items, total) = app.store.audit_log(query.page, query.kind.as_deref(), query.search.as_deref()).await?;
    Ok(Json(json!({ "items": items, "total": total, "page_size": PAGE })))
}
