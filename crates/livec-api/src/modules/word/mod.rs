//! Words that no text of a user may contain.

mod repo;
mod service;

use std::{collections::BTreeSet, sync::Arc};

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, AppState},
    auth::Admin,
    error::ApiError,
};
pub(crate) use repo::load_words;
pub(crate) use service::BlockedWords;
use service::checked;

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/blocked-words", get(list).put(replace))
}

#[derive(Serialize, Deserialize)]
struct Words {
    words: Vec<String>,
}

async fn list(_: Admin, State(app): AppState) -> Result<Json<Words>, ApiError> {
    Ok(Json(Words { words: load_words(&app.store.pool).await? }))
}

async fn replace(Admin(admin): Admin, State(app): AppState, Json(Words { words }): Json<Words>) -> Result<StatusCode, ApiError> {
    let words: BTreeSet<String> = checked(&words).ok_or(ApiError::invalid("invalid_words"))?;
    app.store.replace_words(&words, &admin).await?;
    Ok(StatusCode::NO_CONTENT)
}
