//! Pictures of rooms: covers that hosts choose, and otherwise a picture of the live broadcast.

mod live;
mod picture;
mod repo;

use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{
        HeaderMap, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, X_CONTENT_TYPE_OPTIONS},
    },
    response::{IntoResponse, Response},
    routing::get,
};
use uuid::Uuid;

use crate::{
    app::{App, AppState},
    auth::{Host, Visitor},
    error::ApiError,
};
pub use live::{Covers, Taking};

pub(crate) fn router() -> Router<Arc<App>> {
    Router::new().route("/api/rooms/{id}/cover", get(show).put(set).delete(remove))
}

async fn show(Visitor { room, .. }: Visitor, State(app): AppState, headers: HeaderMap) -> Result<Response, ApiError> {
    let live = app.covers.picture(&room);
    let current = room.cover.or(live.as_ref().map(|picture| picture.version)).ok_or(ApiError::NO_COVER)?;
    let common = |version: Uuid| {
        [
            (ETAG, format!("\"{version}\"")),
            (CACHE_CONTROL, "private, no-cache".into()),
            (X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ]
    };
    // The browser may name several, and a proxy may mark them as weak
    let known = headers.get_all(IF_NONE_MATCH).iter().filter_map(|value| value.to_str().ok());
    if known.into_iter().any(|known| known.contains(&format!("\"{current}\""))) {
        return Ok((StatusCode::NOT_MODIFIED, common(current)).into_response());
    }
    let (version, jpeg) = match live {
        Some(picture) => (picture.version, picture.jpeg),
        None => app.store.cover(room.id).await?.ok_or(ApiError::NO_COVER)?,
    };
    Ok((common(version), [(CONTENT_TYPE, "image/jpeg")], jpeg).into_response())
}

async fn set(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>, data: Bytes) -> Result<StatusCode, ApiError> {
    let jpeg = app.covers.convert(data).await?;
    if app.store.set_cover(id, &jpeg, &user).await? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::NO_ROOM) }
}

async fn remove(Host(user): Host, State(app): AppState, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    app.store.remove_cover(id, &user).await?;
    Ok(StatusCode::NO_CONTENT)
}
