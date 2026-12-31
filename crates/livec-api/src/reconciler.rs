//! Compares stored state with the media servers and repairs differences.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use serde_json::json;
use tokio::{sync::Notify, time::timeout};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    kit::credential::{random_secret, unix_now},
    modules::{
        broadcast::{ActiveBroadcast, Ended, Status},
        meeting,
    },
    servers::{
        livekit::{HOST, Person, Stage, StageError, StageState, is_meeting},
        srs::{Delivery, LiveStream, MediaError},
    },
    store::Store,
};

const INTERVAL: Duration = Duration::from_secs(5);
const INTERVAL_WHILE_CONNECTING: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum ReconcileError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("database: {0}")]
    Store(#[from] sqlx::Error),
}

pub struct Reconciler<D, S> {
    store: Store,
    media: D,
    stage: S,
    /// Where the composite publishes, such as `rtmp://srs/live`.
    composite_target: String,
    /// The last look at a server failed or has not happened, so people may have had no chance to return.
    media_recovering: bool,
    stage_recovering: bool,
    meetings_recovering: bool,
}

impl<D: Delivery, S: Stage> Reconciler<D, S> {
    pub fn new(store: Store, media: D, stage: S, composite_target: String) -> Self {
        Self { store, media, stage, composite_target, media_recovering: true, stage_recovering: true, meetings_recovering: true }
    }

    /// Runs until `stop`, but finishes its round. `wake` and changed access start a round at once.
    pub async fn run(mut self, wake: Arc<Notify>, stop: CancellationToken) {
        let mut access = self.store.access_changes();
        while !stop.is_cancelled() {
            let pause = match self.round().await {
                Ok(true) => INTERVAL_WHILE_CONNECTING,
                Ok(false) => INTERVAL,
                Err(error) => {
                    tracing::warn!(%error, "reconcile round incomplete");
                    INTERVAL
                }
            };
            let woken = async {
                tokio::select! { () = wake.notified() => {}, _ = access.changed() => {} }
            };
            let _ = timeout(pause, stop.run_until_cancelled(woken)).await;
        }
    }

    /// Returns whether a broadcast is about to go live.
    pub async fn round(&mut self) -> Result<bool, ReconcileError> {
        // Read stored state first: a publisher stored here is missing below only if it has gone or just connected
        let active = self.active().await;
        let (stages, meetings) = self.look().await;
        // An error in one part does not keep the other from its work
        let broadcasts = match active {
            Ok(active) => self.check_broadcasts(&active, stages).await,
            Err(error) => Err(error),
        };
        let meetings = self.check_meetings(meetings).await;
        let result = broadcasts.and_then(|is_connecting| meetings.map(|()| is_connecting));
        if result.is_ok() {
            self.store.background.reconciled.set(unix_now());
        }
        result
    }

    async fn active(&self) -> Result<Vec<ActiveBroadcast>, ReconcileError> {
        // Repairs what a failed refresh missed
        self.store.refresh().await?;
        let active = self.store.active().await?;
        self.check_players(&active).await?;
        Ok(active)
    }

    /// Asks the stage server once for the stages and the rooms of the meetings. Those are missing when it does not answer.
    async fn look(&self) -> (Result<HashMap<String, StageState>, StageError>, Option<HashMap<String, Vec<Person>>>) {
        let rooms = match self.stage.rooms().await {
            Ok(rooms) => rooms,
            Err(error) => return (Err(error), None),
        };
        let (meetings, stages): (HashMap<_, _>, HashMap<_, _>) = rooms.into_iter().partition(|(name, _)| is_meeting(name));
        (self.with_composites(stages).await, Some(meetings))
    }

    async fn with_composites(&self, stages: HashMap<String, Vec<Person>>) -> Result<HashMap<String, StageState>, StageError> {
        let composites = if stages.is_empty() { vec![] } else { self.stage.composites().await? };
        let mut stages: HashMap<_, _> =
            stages.into_iter().map(|(name, people)| (name, StageState { people, composites: vec![] })).collect();
        for (name, id) in composites {
            if let Some(stage) = stages.get_mut(&name) {
                stage.composites.push(id);
            }
        }
        Ok(stages)
    }

    /// `rooms` is missing when the stage server did not answer.
    async fn check_meetings(&mut self, rooms: Option<HashMap<String, Vec<Person>>>) -> Result<(), ReconcileError> {
        let Some(rooms) = rooms else {
            if !self.meetings_recovering {
                tracing::warn!("meetings not checked");
            }
            self.meetings_recovering = true;
            return Ok(());
        };
        meeting::check(&self.store, &self.stage, &rooms, self.meetings_recovering).await?;
        self.meetings_recovering = false;
        Ok(())
    }

    async fn check_broadcasts(
        &mut self,
        active: &[ActiveBroadcast],
        stages: Result<HashMap<String, StageState>, StageError>,
    ) -> Result<bool, ReconcileError> {
        let stages = self.check_stages(active, stages).await?;
        let result = self.check_streams(active, stages.as_ref()).await;
        self.media_recovering = result.is_err();
        result
    }

    /// Disconnects players whom the rule of their room refuses now. When a server does not answer, nobody is.
    async fn check_players(&self, active: &[ActiveBroadcast]) -> Result<(), ReconcileError> {
        if active.is_empty() && self.store.players().is_empty() {
            return Ok(());
        }
        let listed = match self.media.players().await {
            Ok(listed) => listed,
            Err(error) => {
                tracing::warn!(%error, "players not checked, will retry");
                return Ok(());
            }
        };
        let (clients, holders): (Vec<_>, Vec<_>) = self.store.players().identify(&listed).into_iter().unzip();
        let admitted = self.store.admitted(&holders).await?;
        for (client, _) in clients.iter().zip(admitted).filter(|(_, is_admitted)| !is_admitted) {
            tracing::info!(client, "disconnecting a player without access");
            if let Err(error) = self.media.disconnect(client).await {
                tracing::warn!(%error, client, "disconnect failed, will retry");
            }
        }
        Ok(())
    }

    /// Returns `None` when the stage server cannot be reached.
    async fn check_stages(
        &mut self,
        active: &[ActiveBroadcast],
        stages: Result<HashMap<String, StageState>, StageError>,
    ) -> Result<Option<HashMap<String, StageState>>, ReconcileError> {
        let stages = match stages {
            Ok(stages) => stages,
            Err(error) => {
                if active.iter().any(|b| b.is_cohost) {
                    tracing::warn!(%error, "stages not checked");
                }
                self.stage_recovering = true;
                return Ok(None);
            }
        };
        if self.stage_recovering {
            self.store.restart_grace(true).await?;
        }

        let empty = StageState::default();
        let cohost: Vec<_> = active.iter().filter(|b| b.is_cohost).collect();
        let seated = self.update_seats(&cohost, &stages).await?;
        for broadcast in cohost {
            let name = broadcast.id.to_string();
            let state = stages.get(&name).unwrap_or(&empty);
            for person in &state.people {
                let allowed = person.identity == HOST || seated.contains(&person.identity);
                if !allowed && let Err(error) = self.stage.remove(&name, &person.identity).await {
                    tracing::warn!(%error, "removing a person without a seat failed, will retry");
                }
            }
            if broadcast.status == Status::Live && !has_host(state) && self.store.host_lost(broadcast.id).await? {
                tracing::info!(room = %broadcast.room_id, "streamer left the stage");
            }
            let needs_composite = state.composites.is_empty() || broadcast.composite_silent;
            if needs_composite && state.people.iter().any(|p| p.identity == HOST && p.is_publishing) {
                self.start_composite(broadcast, &state.composites).await?;
            }
        }
        self.close_unknown_stages(active, &stages).await?;
        self.stage_recovering = false;
        Ok(Some(stages))
    }

    /// Gives the identities of everyone who holds a seat.
    async fn update_seats(
        &self,
        cohost: &[&ActiveBroadcast],
        stages: &HashMap<String, StageState>,
    ) -> Result<HashSet<String>, ReconcileError> {
        if cohost.is_empty() {
            return Ok(HashSet::new());
        }
        let broadcasts: Vec<Uuid> = cohost.iter().map(|b| b.id).collect();
        let people = broadcasts.iter().filter_map(|id| stages.get(&id.to_string())).flat_map(|s| &s.people);
        let present: Vec<Uuid> = people.filter_map(|p| Uuid::parse_str(&p.identity).ok()).collect();
        let seated = self.store.update_seats(&broadcasts, &present, self.stage_recovering).await?;
        Ok(seated.iter().map(Uuid::to_string).collect())
    }

    /// Closes stages without a broadcast. A stage opened after `active` was read is found by reading again.
    async fn close_unknown_stages(
        &self,
        active: &[ActiveBroadcast],
        stages: &HashMap<String, StageState>,
    ) -> Result<(), ReconcileError> {
        let is_known = |name: &str, active: &[ActiveBroadcast]| active.iter().any(|b| b.id.to_string() == name);
        if stages.keys().all(|name| is_known(name, active)) {
            return Ok(());
        }
        let active = self.store.active().await?;
        for name in stages.keys().filter(|name| !is_known(name, &active)) {
            if let Err(error) = self.stage.close(name).await {
                tracing::warn!(%error, "closing a stage failed, will retry");
            }
        }
        Ok(())
    }

    /// Disconnects publishers without a broadcast. One accepted after `active` was read is found by reading again.
    async fn disconnect_unknown_streams(
        &self,
        active: &[ActiveBroadcast],
        streams: &HashMap<String, LiveStream>,
    ) -> Result<(), ReconcileError> {
        let is_known = |name: &str, client: &str, active: &[ActiveBroadcast]| {
            active.iter().any(|b| b.publisher_id.as_deref() == Some(client) && b.room_id.to_string() == name)
        };
        if streams.iter().all(|(name, stream)| is_known(name, &stream.client_id, active)) {
            return Ok(());
        }
        let active = self.store.active().await?;
        for (name, stream) in streams.iter().filter(|(name, stream)| !is_known(name, &stream.client_id, &active)) {
            tracing::info!(stream = name, client = stream.client_id, "disconnecting publisher without a broadcast");
            if let Err(error) = self.media.disconnect(&stream.client_id).await {
                tracing::warn!(%error, stream = name, "disconnect failed, will retry");
            }
        }
        Ok(())
    }

    async fn start_composite(&self, broadcast: &ActiveBroadcast, silent: &[String]) -> Result<(), ReconcileError> {
        for id in silent {
            // Fails when its worker is gone; its key is replaced below in any case
            if let Err(error) = self.stage.stop_composite(id).await {
                tracing::warn!(room = %broadcast.room_id, %error, "silent composite did not stop");
            }
        }
        let key = random_secret();
        if self.store.set_composite_key(broadcast.id, &key).await? {
            let url = format!("{}/{}?composite={key}", self.composite_target, broadcast.room_id);
            match self.stage.start_composite(broadcast.id, url).await {
                Ok(()) => tracing::info!(room = %broadcast.room_id, "composite started"),
                Err(error) => tracing::warn!(room = %broadcast.room_id, %error, "composite did not start, will retry"),
            }
        }
        Ok(())
    }

    async fn check_streams(
        &self,
        active: &[ActiveBroadcast],
        stages: Option<&HashMap<String, StageState>>,
    ) -> Result<bool, ReconcileError> {
        let streams = self.media.live_streams().await?;
        self.store.set_live_streams(streams.clone());
        if self.media_recovering {
            self.store.restart_grace(false).await?;
        }

        let mut connecting = false;
        for broadcast in active {
            let on_air = !broadcast.is_cohost || stages.and_then(|s| s.get(&broadcast.id.to_string())).is_some_and(has_host);
            connecting |= self.check_stream(broadcast, &streams, on_air).await?;
        }

        self.disconnect_unknown_streams(active, &streams).await?;
        let ended = self.store.end_expired(stages.is_some()).await?;
        for Ended { room_id, reason, .. } in ended {
            tracing::info!(room = %room_id, reason = json!(reason).as_str(), "broadcast ended after waiting for its publisher");
        }
        Ok(connecting)
    }

    /// `on_air` tells whether a picture makes the broadcast live. Returns whether it is about to go live.
    async fn check_stream(
        &self,
        broadcast: &ActiveBroadcast,
        streams: &HashMap<String, LiveStream>,
        on_air: bool,
    ) -> Result<bool, ReconcileError> {
        let waiting = broadcast.status != Status::Live;
        let Some(client) = &broadcast.publisher_id else { return Ok(waiting && broadcast.is_cohost && on_air) };
        match streams.get(&broadcast.room_id.to_string()).filter(|s| s.client_id == *client) {
            Some(stream) if waiting && stream.short_side.is_some() && on_air => {
                if self.store.picture_seen(broadcast.id, client).await? {
                    tracing::info!(room = %broadcast.room_id, "broadcast live");
                }
                Ok(false)
            }
            Some(_) => Ok(waiting && on_air),
            None if broadcast.publisher_settled => {
                if self.store.publisher_lost(broadcast.room_id, client).await? {
                    tracing::warn!(room = %broadcast.room_id, "repaired a missed disconnect");
                }
                Ok(false)
            }
            None => Ok(true),
        }
    }
}

fn has_host(state: &StageState) -> bool {
    state.people.iter().any(|p| p.identity == HOST)
}
