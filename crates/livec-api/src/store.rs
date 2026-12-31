//! Database access. A state change is one conditional statement, or a transaction that first locks the rows it decides on,
//! so late or repeated events change nothing.
//!
//! Rooms, their replays and sessions are read by every client every few seconds, so they are answered from memory. This is
//! correct only while a single process changes the database.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use prometheus_client::metrics::histogram::Histogram;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::{OnceCell, broadcast, watch};
use uuid::Uuid;

use crate::{
    metrics::Background,
    modules::{
        account::User,
        broadcast::Ended,
        chat::Chat,
        figure::Figures,
        notification::Notice,
        playback::Players,
        recording::Recording,
        room::{Room, load_rooms},
        word::{BlockedWords, load_words},
    },
    servers::srs::LiveStream,
};

pub(crate) type Result<T> = std::result::Result<T, sqlx::Error>;

/// How long a session is trusted without asking the database. Changes of a user end the trust at once.
const SESSION_TRUST: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct Store {
    pub pool: PgPool,
    /// Time of each load of the rooms.
    pub refresh_seconds: Histogram,
    pub background: Background,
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
    /// The replays of the rooms that somebody asked for. Calls for one room share its cell and so its load.
    replays: Mutex<HashMap<Uuid, Arc<OnceCell<Vec<Recording>>>>>,
    sessions: Mutex<Sessions>,
    /// Locked during a change of the list, so that changes reach the memory in their order.
    words: tokio::sync::RwLock<BlockedWords>,
    chat: Chat,
    players: Players,
    /// Broadcasts in the media server at the last look, by stream name.
    live_streams: Mutex<HashMap<String, LiveStream>>,
    /// Tells that somebody may have lost the access to a room.
    access: watch::Sender<()>,
    /// Tells that somebody may have left a meeting.
    stays: watch::Sender<()>,
    notices: Notices,
    /// What was counted since it was last stored.
    figures: Mutex<Figures>,
}

/// Events for the notification channels.
struct Notices(broadcast::Sender<Notice>);

impl Default for Notices {
    fn default() -> Self {
        Self(broadcast::Sender::new(1024))
    }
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
        let store = Self { pool, refresh_seconds, background: Background::default(), memory: Arc::default() };
        store.refresh().await?;
        *store.words().write().await = BlockedWords::new(&load_words(&store.pool).await?);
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
        let rooms = load_rooms(&self.pool, None).await;
        self.refresh_seconds.observe(start.elapsed().as_secs_f64());
        let rooms = rooms?;
        let ids: HashSet<Uuid> = rooms.iter().map(|room| room.id).collect();
        let old = self.memory();
        let is_changed = {
            let new: HashMap<Uuid, &Room> = rooms.iter().map(|room| (room.id, room)).collect();
            old.iter().any(|room| !new.get(&room.id).is_some_and(|new| room.has_same_access(new)))
        };
        *self.memory.rooms.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(rooms);
        if is_changed {
            self.access_changed();
        }
        // A request may have asked for the replays of a room while it was deleted
        self.replays().retain(|room, _| ids.contains(room));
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

    pub(crate) fn words(&self) -> &tokio::sync::RwLock<BlockedWords> {
        &self.memory.words
    }

    pub fn chat(&self) -> &Chat {
        &self.memory.chat
    }

    pub(crate) fn players(&self) -> &Players {
        &self.memory.players
    }

    pub(crate) fn set_live_streams(&self, streams: HashMap<String, LiveStream>) {
        *self.memory.live_streams.lock().unwrap_or_else(PoisonError::into_inner) = streams;
    }

    pub(crate) fn live_stream(&self, room: Uuid) -> Option<LiveStream> {
        self.memory.live_streams.lock().unwrap_or_else(PoisonError::into_inner).get(&room.to_string()).cloned()
    }

    /// Makes the open chats of rooms and the reconciler check again who may stay. Changes of rooms do this with their refresh.
    pub fn access_changed(&self) {
        self.memory.access.send_replace(());
    }

    pub(crate) fn access_changes(&self) -> watch::Receiver<()> {
        self.memory.access.subscribe()
    }

    /// Makes the open chats of meetings check again who is there.
    pub(crate) fn stays_changed(&self) {
        self.memory.stays.send_replace(());
    }

    pub(crate) fn stay_changes(&self) -> watch::Receiver<()> {
        self.memory.stays.subscribe()
    }

    pub(crate) fn figures(&self) -> MutexGuard<'_, Figures> {
        self.memory.figures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn send_notice(&self, notice: Notice) {
        // Fails only when nobody delivers, as in tests
        let _ = self.memory.notices.0.send(notice);
    }

    /// Gives the events from now on.
    pub fn notices(&self) -> broadcast::Receiver<Notice> {
        self.memory.notices.0.subscribe()
    }

    pub(crate) fn memory(&self) -> Arc<Vec<Room>> {
        self.memory.rooms.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn replays(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<OnceCell<Vec<Recording>>>>> {
        self.memory.replays.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Commits what can change the replays of the rooms, and forgets them. An error may come after the change was stored,
    /// so they are forgotten then too. A load that already runs ends in a cell that nobody finds any more.
    pub(crate) async fn commit_replays(&self, tx: Transaction<'_, Postgres>, rooms: &[Uuid]) -> Result<()> {
        let result = tx.commit().await;
        let mut replays = self.replays();
        for room in rooms {
            replays.remove(room);
        }
        result
    }

    /// Commits the end of broadcasts, which adds replays.
    pub(crate) async fn commit_ends(&self, tx: Transaction<'_, Postgres>, ended: &[Ended]) -> Result<()> {
        let rooms: Vec<Uuid> = ended.iter().map(|broadcast| broadcast.room_id).collect();
        self.commit_replays(tx, &rooms).await
    }

    fn sessions(&self) -> MutexGuard<'_, Sessions> {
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
    use sqlx::{
        Connection, PgConnection,
        postgres::{PgConnectOptions, PgPoolOptions},
    };

    use super::*;
    use crate::modules::{
        account::Role,
        broadcast::PublishCredential,
        room::{Changed, Mode},
    };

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
        // One poll can finish a query, but not one that waits for this lock
        let mut lock = store.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE rooms").execute(&mut *lock).await.unwrap();
        assert!(cancelled.as_mut().now_or_never().is_none());
        assert_eq!(loads(&store), before + 2, "the second one is loading");
        drop(cancelled);
        assert_eq!(store.room(room).unwrap().name, "old");
        lock.rollback().await.unwrap();
        last.await.unwrap();
        assert_eq!(loads(&store), before + 3);
        assert_eq!(store.room(room).unwrap().name, "new");
    }

    /// Adds a broadcast that is live.
    async fn go_live(store: &Store, room: Uuid) {
        let broadcast = store.create_broadcast(room, None).await.unwrap().unwrap();
        store.set_stream_key(room, "key", None).await.unwrap();
        assert!(store.accept_publisher(room, "c", PublishCredential::StreamKey("key")).await.unwrap());
        assert!(store.picture_seen(broadcast, "c").await.unwrap());
    }

    async fn end(store: &Store, room: Uuid) {
        let by = User { id: Uuid::new_v4(), username: "admin".into(), role: Role::Admin };
        assert!(store.end_broadcast(room, &by).await.unwrap().is_some());
    }

    #[sqlx::test]
    async fn first_calls_for_replays_share_one_query(options: PgPoolOptions, connect: PgConnectOptions) {
        let (store, room) = store_with_room(options.max_connections(1).connect_with(connect.clone()).await.unwrap()).await;
        go_live(&store, room).await;
        end(&store, room).await;
        let mut other = PgConnection::connect_with(&connect).await.unwrap();

        let only = store.pool.acquire().await.unwrap();
        let mut waiting: Vec<_> = (0..5).map(|_| Box::pin(store.recordings(room))).collect();
        assert!(waiting.iter_mut().all(|call| call.now_or_never().is_none()));
        drop(only);
        // The others go on when the first one has gone
        drop(waiting.remove(0));
        assert_eq!(waiting.remove(0).await.unwrap().len(), 1);
        sqlx::query("UPDATE broadcasts SET live_at = NULL").execute(&mut other).await.unwrap();
        for call in waiting {
            assert_eq!(call.await.unwrap().len(), 1, "a second query");
        }
    }

    #[sqlx::test]
    async fn a_failed_load_of_replays_is_not_remembered(pool: PgPool) {
        let (store, room) = store_with_room(pool).await;
        go_live(&store, room).await;
        end(&store, room).await;
        sqlx::query("ALTER TABLE recordings RENAME TO hidden").execute(&store.pool).await.unwrap();
        assert!(store.recordings(room).await.is_err());
        sqlx::query("ALTER TABLE hidden RENAME TO recordings").execute(&store.pool).await.unwrap();
        assert_eq!(store.recordings(room).await.unwrap().len(), 1);
    }

    #[sqlx::test]
    async fn a_running_load_of_replays_does_not_count_after_a_change(pool: PgPool) {
        let (store, room) = store_with_room(pool).await;
        go_live(&store, room).await;
        let running = store.replays().entry(room).or_default().clone();
        end(&store, room).await;
        running.set(vec![]).unwrap();
        assert_eq!(store.recordings(room).await.unwrap().len(), 1);
    }

    #[sqlx::test]
    async fn replays_of_deleted_rooms_leave_the_memory(pool: PgPool) {
        let (store, room) = store_with_room(pool).await;
        let owner = store.room(room).unwrap().owner_id.unwrap();
        let other = store.create_room(owner, "other", Mode::Standard, "", None).await.unwrap();
        store.recordings(other).await.unwrap();
        assert_eq!(store.delete_room(room, None).await.unwrap(), Changed::Yes);
        // This call passed the check for the room before
        store.recordings(room).await.unwrap();
        store.refresh().await.unwrap();
        assert!(store.replays().keys().eq([&other]));
    }
}
