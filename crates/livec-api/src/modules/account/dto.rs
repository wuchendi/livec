//! Requests and answers about users and sessions.

use serde::{Deserialize, Serialize};

use super::{Role, User};

/// The signed-in user, and what the web app may offer.
#[derive(Serialize)]
pub struct Me {
    #[serde(flatten)]
    pub user: User,
    /// This installation offers co-hosting.
    pub cohost: bool,
}

#[derive(Deserialize)]
pub struct Login {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct PasswordChange {
    pub current: String,
    pub new: String,
}

#[derive(Deserialize)]
pub struct NewUser {
    pub username: String,
    pub password: String,
    pub role: Role,
}

#[derive(Deserialize)]
pub struct UserChange {
    pub role: Option<Role>,
    pub password: Option<String>,
}
