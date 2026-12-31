//! Refused and failed requests. The body has a code, which clients turn into a message.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{
    modules::account::{AccountError, WeakPassword},
    servers::livekit::StageError,
};

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{1}")]
    Refused(StatusCode, &'static str),
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("files: {0}")]
    Files(#[from] std::io::Error),
    #[error("accounts: {0}")]
    Account(#[from] AccountError),
    #[error("stage server: {0}")]
    Stage(#[from] StageError),
}

impl ApiError {
    pub const SIGNED_OUT: Self = Self::Refused(StatusCode::UNAUTHORIZED, "signed_out");
    pub const WRONG_LOGIN: Self = Self::Refused(StatusCode::UNAUTHORIZED, "wrong_login");
    pub const FORBIDDEN: Self = Self::Refused(StatusCode::FORBIDDEN, "forbidden");
    pub const BANNED: Self = Self::Refused(StatusCode::FORBIDDEN, "banned");
    pub const WRONG_ORIGIN: Self = Self::Refused(StatusCode::FORBIDDEN, "wrong_origin");
    pub const ROOM_PASSWORD: Self = Self::Refused(StatusCode::FORBIDDEN, "room_password");
    pub const ROOM_PRIVATE: Self = Self::Refused(StatusCode::FORBIDDEN, "room_private");
    pub const MEETING_PASSWORD: Self = Self::Refused(StatusCode::FORBIDDEN, "meeting_password");
    pub const NO_ROOM: Self = Self::Refused(StatusCode::NOT_FOUND, "room_not_found");
    pub const NO_MEETING: Self = Self::Refused(StatusCode::NOT_FOUND, "meeting_not_found");
    pub const NO_USER: Self = Self::Refused(StatusCode::NOT_FOUND, "user_not_found");
    pub const UNKNOWN_BROADCAST: Self = Self::Refused(StatusCode::NOT_FOUND, "broadcast_not_found");
    pub const NO_REPLAY: Self = Self::Refused(StatusCode::NOT_FOUND, "recording_not_found");
    pub const NO_CLIP: Self = Self::Refused(StatusCode::NOT_FOUND, "clip_not_found");
    pub const NO_COVER: Self = Self::Refused(StatusCode::NOT_FOUND, "cover_not_found");
    pub const NO_BROADCAST: Self = Self::conflict("no_broadcast");
    pub const TIMEOUT: Self = Self::Refused(StatusCode::SERVICE_UNAVAILABLE, "timeout");
    pub const INTERNAL: Self = Self::Refused(StatusCode::INTERNAL_SERVER_ERROR, "internal");

    pub const fn conflict(code: &'static str) -> Self {
        Self::Refused(StatusCode::CONFLICT, code)
    }

    pub const fn invalid(code: &'static str) -> Self {
        Self::Refused(StatusCode::UNPROCESSABLE_ENTITY, code)
    }

    pub const fn too_many(code: &'static str) -> Self {
        Self::Refused(StatusCode::TOO_MANY_REQUESTS, code)
    }
}

impl From<WeakPassword> for ApiError {
    fn from(weakness: WeakPassword) -> Self {
        Self::invalid(match weakness {
            WeakPassword::Length => "password_length",
            WeakPassword::Common => "password_common",
        })
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Refused(status, code) => (status, code),
            Self::Stage(error) => {
                tracing::warn!(%error, "stage request failed");
                (StatusCode::BAD_GATEWAY, "stage_unavailable")
            }
            error => {
                tracing::error!(%error, "request failed");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        };
        (status, Json(json!({ "error": code }))).into_response()
    }
}
