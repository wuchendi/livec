//! Database access. A state change is one conditional statement, or a transaction that first locks the rows it decides on,
//! so late or repeated events change nothing.
//!
//! Rooms and sessions are read by every client every few seconds, so they are answered from memory. This is correct only
//! while a single process changes the database.

mod audit;
mod broadcasts;
mod recordings;
mod rooms;
mod stage;

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use prometheus_client::metrics::histogram::Histogram;
use sqlx::PgPool;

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
    /// Time of each load of the rooms.
    pub refresh_seconds: Histogram,
    memory: Arc<Memory>,
}

#[derive(Default)]
struct Memory {
    /// All rooms: live ones first, then other active ones, then the newest.
    rooms: RwLock<Arc<Vec<Room>>>,
    /// Counts the loads of the rooms that were started.
    loads: AtomicU64,
    /// Number of the last load that succeeded. Loads hold the lock, so an older result never replaces a newer one.
    loaded: tokio::sync::Mutex<u64>,
    sessions: Mutex<Sessions>,
    chat: Chat,
}

#[derive(Default)]
struct Sessions {
    users: HashMap<Vec<u8>, (User, Instant)>,
    /// Counts how often everything was forgotten.
    generation: u64,
}

impl Store {
    pub async fn open(pool: PgPool) -> Result<Self> {
        let refresh_seconds = Histogram::new([0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0]);
        let store = Self { pool, refresh_seconds, memory: Arc::default() };
        store.refresh().await?;
        Ok(store)
    }

    /// Reads all rooms again. Calls that wait share the next load; one that already runs may miss their changes.
    pub async fn refresh(&self) -> Result<()> {
        let seen = self.memory.loads.load(Ordering::SeqCst);
        let mut loaded = self.memory.loaded.lock().await;
        if *loaded > seen {
            return Ok(());
        }
        let number = self.memory.loads.fetch_add(1, Ordering::SeqCst) + 1;
        let start = Instant::now();
        let rooms = self.load_rooms().await;
        self.refresh_seconds.observe(start.elapsed().as_secs_f64());
        *self.memory.rooms.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(rooms?);
        *loaded = number;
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

    fn memory(&self) -> Arc<Vec<Room>> {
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

#[cfg(test)]
mod tests {
    use std::pin::pin;

    use futures_util::{FutureExt, future::join_all};
    use uuid::Uuid;

    use super::*;
    use crate::accounts::Role;

    async fn store_with_room(pool: PgPool) -> (Store, Uuid) {
        let store = Store::open(pool).await.unwrap();
        let owner = store.create_user("owner", "password", Role::Streamer, None).await.unwrap().unwrap();
        let room = store.create_room(owner, "old", Mode::Standard, "", None).await.unwrap();
        (store, room)
    }

    /// Changes the room without a refresh.
    async fn rename(store: &Store, name: &str) {
        sqlx::query("UPDATE rooms SET name = $1").bind(name).execute(&store.pool).await.unwrap();
    }

    fn loads(store: &Store) -> u64 {
        store.memory.loads.load(Ordering::SeqCst)
    }

    #[sqlx::test]
    async fn waiting_refreshes_share_one_load(pool: PgPool) {
        let (store, room) = store_with_room(pool).await;
        let before = loads(&store);
        let turn = store.memory.loaded.lock().await;
        let mut waiting = pin!(join_all((0..5).map(|_| store.refresh())));
        assert!(waiting.as_mut().now_or_never().is_none());
        rename(&store, "new").await;
        drop(turn);
        assert!(waiting.await.iter().all(Result::is_ok));
        assert_eq!(loads(&store), before + 1);
        assert_eq!(store.room(room).unwrap().name, "new");
    }

    #[sqlx::test]
    async fn a_running_load_does_not_count_for_a_later_call(pool: PgPool) {
        let (store, room) = store_with_room(pool).await;
        let mut turn = store.memory.loaded.lock().await;
        let running = store.memory.loads.fetch_add(1, Ordering::SeqCst) + 1;
        rename(&store, "new").await;
        let mut later = pin!(store.refresh());
        assert!(later.as_mut().now_or_never().is_none());
        *turn = running;
        drop(turn);
        later.await.unwrap();
        assert_eq!(loads(&store), running + 1);
        assert_eq!(store.room(room).unwrap().name, "new");
    }

    #[sqlx::test]
    async fn after_a_failed_or_cancelled_load_the_next_one_loads(pool: PgPool) {
        let (store, room) = store_with_room(pool).await;
        let before = loads(&store);
        let turn = store.memory.loaded.lock().await;
        let mut failing = pin!(store.refresh());
        let mut cancelled = Box::pin(store.refresh());
        let mut last = pin!(store.refresh());
        assert!(failing.as_mut().now_or_never().is_none());
        assert!(cancelled.as_mut().now_or_never().is_none());
        assert!(last.as_mut().now_or_never().is_none());
        rename(&store, "new").await;
        sqlx::query("ALTER TABLE rooms RENAME TO hidden").execute(&store.pool).await.unwrap();
        drop(turn);
        assert!(failing.await.is_err());
        sqlx::query("ALTER TABLE hidden RENAME TO rooms").execute(&store.pool).await.unwrap();
        assert!(cancelled.as_mut().now_or_never().is_none());
        assert_eq!(loads(&store), before + 2, "the second one is loading");
        drop(cancelled);
        assert_eq!(store.room(room).unwrap().name, "old");
        last.await.unwrap();
        assert_eq!(loads(&store), before + 3);
        assert_eq!(store.room(room).unwrap().name, "new");
    }
}
