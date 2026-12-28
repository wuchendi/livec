//! Database access. A state change is one conditional statement, or a transaction that first locks the rows it decides on,
//! so late or repeated events change nothing.
//!
//! Rooms, replays and sessions are read by every client every few seconds, so they are answered from memory. This is
//! correct only while a single process changes the database.

mod audit;
mod broadcasts;
mod recordings;
mod rooms;
mod stage;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::{Duration, Instant},
};

use sqlx::PgPool;
use uuid::Uuid;

use crate::{accounts::User, chat::Chat};

pub use audit::{AUDIT_PAGE, AuditEntry, Subject};
pub(crate) use audit::{record, record_by};
pub(crate) use broadcasts::end_broadcasts;
pub use broadcasts::{ActiveBroadcast, EndReason, Ended, PublishCredential, Status};
pub use recordings::{ExpiredRecording, Recording, UnrecordedBroadcast};
pub use rooms::{Changed, Mode, Room, RoomEdit};
pub use stage::{Accepted, Member};

type Result<T> = std::result::Result<T, sqlx::Error>;

/// How long a session is trusted without asking the database. Changes of a user end the trust at once.
const SESSION_TRUST: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct Store {
    pub pool: PgPool,
    memory: Arc<Memory>,
}

#[derive(Default)]
struct Memory {
    rooms: RwLock<Arc<Rooms>>,
    /// Makes refreshes wait for each other, so an older result never replaces a newer one.
    refreshing: tokio::sync::Mutex<()>,
    sessions: Mutex<Sessions>,
    chat: Chat,
}

/// All rooms and their replays.
#[derive(Default)]
struct Rooms {
    /// Live rooms first, then other active ones, then the newest.
    list: Vec<Room>,
    recordings: HashMap<Uuid, Vec<Recording>>,
}

#[derive(Default)]
struct Sessions {
    users: HashMap<Vec<u8>, (User, Instant)>,
    /// Counts how often everything was forgotten.
    generation: u64,
}

impl Store {
    pub async fn open(pool: PgPool) -> Result<Self> {
        let store = Self { pool, memory: Arc::default() };
        store.refresh().await?;
        Ok(store)
    }

    /// Reads all rooms and replays again.
    pub async fn refresh(&self) -> Result<()> {
        let _turn = self.memory.refreshing.lock().await;
        let (list, all) = tokio::try_join!(self.load_rooms(), self.load_recordings())?;
        let mut recordings: HashMap<Uuid, Vec<Recording>> = HashMap::new();
        for recording in all {
            recordings.entry(recording.room_id).or_default().push(recording);
        }
        *self.memory.rooms.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(Rooms { list, recordings });
        Ok(())
    }

    /// Refreshes after a change. The change is already stored, so a failure must not look like a failed change; the
    /// next reconcile round refreshes again.
    pub(crate) async fn after_change(&self) {
        if let Err(error) = self.refresh().await {
            tracing::warn!(%error, "rooms not refreshed after a change");
        }
    }

    pub fn chat(&self) -> &Chat {
        &self.memory.chat
    }

    fn memory(&self) -> Arc<Rooms> {
        self.memory.rooms.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn sessions(&self) -> std::sync::MutexGuard<'_, Sessions> {
        self.memory.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives a remembered user, or the generation to remember one with.
    pub(crate) fn remembered_user(&self, token: &[u8]) -> std::result::Result<User, u64> {
        let sessions = self.sessions();
        match sessions.users.get(token) {
            Some((user, since)) if since.elapsed() < SESSION_TRUST => Ok(user.clone()),
            _ => Err(sessions.generation),
        }
    }

    /// Does nothing when a user changed since `generation`, because the user may have been read before that.
    pub(crate) fn remember_user(&self, token: Vec<u8>, user: &User, generation: u64) {
        let mut sessions = self.sessions();
        if sessions.generation == generation {
            sessions.users.retain(|_, (_, since)| since.elapsed() < SESSION_TRUST);
            sessions.users.insert(token, (user.clone(), Instant::now()));
        }
    }

    /// Must follow every change of a user or a deleted session.
    pub(crate) fn forget_users(&self) {
        let mut sessions = self.sessions();
        sessions.users.clear();
        sessions.generation += 1;
    }
}
