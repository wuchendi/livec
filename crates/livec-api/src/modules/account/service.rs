//! Passwords and signing in.

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use serde_json::json;
use tokio::sync::Semaphore;

use super::{SignIn, User};
use crate::{app::App, error::ApiError, kit::client::Client, modules::audit::Subject};

pub(super) const MAX_USERNAME: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("password hashing: {0}")]
    Hash(String),
}

pub(crate) type Result<T> = std::result::Result<T, AccountError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WeakPassword {
    #[error("the password must have 10 to 100 characters")]
    Length,
    #[error("the password is on a list of common passwords")]
    Common,
}

/// Those with 10 or more characters among the 100,000 most used passwords of the UK's National Cyber Security Centre, in
/// lower case.
const COMMON_PASSWORDS: &str = include_str!("common-passwords.txt");

pub fn check_password(password: &str) -> std::result::Result<(), WeakPassword> {
    if !(10..=100).contains(&password.chars().count()) {
        return Err(WeakPassword::Length);
    }
    let password = password.to_lowercase();
    if COMMON_PASSWORDS.lines().any(|common| common == password) { Err(WeakPassword::Common) } else { Ok(()) }
}

/// Every password check needs 19 MB of memory, so a flood of sign-ins has to wait.
static PASSWORD_WORK: Semaphore = Semaphore::const_new(4);

async fn password_work<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    let _permit = PASSWORD_WORK.acquire().await.map_err(|e| AccountError::Hash(e.to_string()))?;
    tokio::task::spawn_blocking(work).await.map_err(|e| AccountError::Hash(e.to_string()))
}

pub(crate) async fn hash_password(password: &str) -> Result<String> {
    let password = password.to_owned();
    let hashed = password_work(move || Argon2::default().hash_password(password.as_bytes()).map(|h| h.to_string()));
    hashed.await?.map_err(|e| AccountError::Hash(e.to_string()))
}

pub(crate) async fn is_password(password: &str, stored: String) -> Result<bool> {
    let password = password.to_owned();
    password_work(move || Argon2::default().verify_password(password.as_bytes(), stored.as_str()).is_ok()).await
}

impl App {
    /// Gives nothing for a wrong password; too many wrong ones pause the network of the client for a while. `signed_in` is
    /// the user who confirms the own password.
    pub(super) async fn authenticate(
        &self,
        username: &str,
        password: &str,
        signed_in: Option<&User>,
    ) -> std::result::Result<Option<User>, ApiError> {
        let username = username.trim().to_lowercase();
        if username.chars().count() > MAX_USERNAME {
            return Ok(None);
        }
        let refuse = async |detail| {
            let action = if signed_in.is_some() { "user.refuse_password" } else { "session.refuse" };
            self.store.audit(signed_in, action, Subject::detail(detail)).await;
        };
        let network = Client::current().network();
        // Counting before the check also stops many attempts at once
        if !self.sign_in_limit.allow(network) {
            if self.sign_in_notice.allow(network) {
                refuse(json!({ "reason": "too_many_passwords" })).await;
            }
            return Err(ApiError::too_many("too_many_passwords"));
        }
        match self.store.authenticate(&username, password).await? {
            SignIn::Accepted(user) => {
                self.sign_in_limit.take_back(&network);
                Ok(Some(user))
            }
            SignIn::Banned => {
                refuse(json!({ "reason": "banned", "user": username })).await;
                Err(ApiError::BANNED)
            }
            SignIn::Wrong => {
                refuse(json!({ "reason": "wrong_password", "user": username })).await;
                Ok(None)
            }
            // Without the name, because it may be a password in the wrong field
            SignIn::Unknown => {
                refuse(json!({ "reason": "unknown_user" })).await;
                Ok(None)
            }
        }
    }
}
