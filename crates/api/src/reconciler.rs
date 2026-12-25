//! Compares stored state with the media servers and repairs differences.

use std::{collections::HashMap, sync::Arc, time::Duration};

use tokio::{sync::Notify, time::timeout};
use uuid::Uuid;

use crate::{
    credential::random_secret,
    media::{Delivery, LiveStream, MediaError},
    stage::{HOST, Stage, StageState},
    store::{ActiveBroadcast, Store},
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
}

impl<D: Delivery, S: Stage> Reconciler<D, S> {
    pub fn new(store: Store, media: D, stage: S, composite_target: String) -> Self {
        Self { store, media, stage, composite_target, media_recovering: true, stage_recovering: true }
    }

    /// Runs until the task is dropped. `wake` starts a round at once.
    pub async fn run(mut self, wake: Arc<Notify>) {
        loop {
            let pause = match self.round().await {
                Ok(true) => INTERVAL_WHILE_CONNECTING,
                Ok(false) => INTERVAL,
                Err(error) => {
                    tracing::warn!(%error, "reconcile round incomplete");
                    INTERVAL
                }
            };
            let _ = timeout(pause, wake.notified()).await;
        }
    }

    /// Returns whether a broadcast is about to go live.
    pub async fn round(&mut self) -> Result<bool, ReconcileError> {
        // Read stored state first: a publisher stored here is missing below only if it has gone or just connected
        let active = self.store.active().await?;
        let stages = self.check_stages(&active).await?;
        let result = self.check_streams(&active, stages.as_ref()).await;
        self.media_recovering = result.is_err();
        result
    }

    /// Returns `None` when the stage server cannot be reached.
    async fn check_stages(&mut self, active: &[ActiveBroadcast]) -> Result<Option<HashMap<String, StageState>>, ReconcileError> {
        let stages = match self.stage.stages().await {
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
        for broadcast in active.iter().filter(|b| b.is_cohost) {
            let name = broadcast.id.to_string();
            let state = stages.get(&name).unwrap_or(&empty);
            let present: Vec<Uuid> = state.people.iter().filter_map(|p| Uuid::parse_str(&p.identity).ok()).collect();
            let seated = self.store.update_seats(broadcast.id, &present, self.stage_recovering).await?;
            for person in &state.people {
                let allowed = person.identity == HOST || seated.iter().any(|id| id.to_string() == person.identity);
                if !allowed && let Err(error) = self.stage.remove(&name, &person.identity).await {
                    tracing::warn!(%error, "removing a person without a seat failed, will retry");
                }
            }
            if !has_host(state) && self.store.host_lost(broadcast.id).await? {
                tracing::info!(room = %broadcast.room_id, "streamer left the stage");
            }
            let needs_composite = state.composites.is_empty() || broadcast.composite_silent;
            if needs_composite && state.people.iter().any(|p| p.identity == HOST && p.is_publishing) {
                self.start_composite(broadcast, &state.composites).await?;
            }
        }

        for name in stages.keys() {
            if !self.store.is_active_stage(name).await?
                && let Err(error) = self.stage.close(name).await
            {
                tracing::warn!(%error, "closing a stage failed, will retry");
            }
        }
        self.stage_recovering = false;
        Ok(Some(stages))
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
        if self.media_recovering {
            self.store.restart_grace(false).await?;
            self.store.restart_grace(true).await?;
        }

        let mut connecting = false;
        for broadcast in active {
            let on_air = !broadcast.is_cohost || stages.and_then(|s| s.get(&broadcast.id.to_string())).is_some_and(has_host);
            connecting |= self.check_stream(broadcast, &streams, on_air).await?;
        }

        for (name, stream) in &streams {
            if !self.store.is_publisher(name, &stream.client_id).await? {
                tracing::info!(stream = name, client = stream.client_id, "disconnecting publisher without a broadcast");
                if let Err(error) = self.media.disconnect(&stream.client_id).await {
                    tracing::warn!(%error, stream = name, "disconnect failed, will retry");
                }
            }
        }

        let mut ended = self.store.end_expired(false).await?;
        if stages.is_some() {
            ended.extend(self.store.end_expired(true).await?);
        }
        for room in ended {
            tracing::info!(%room, "broadcast ended after waiting for its publisher");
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
        let waiting = broadcast.status != "live";
        let Some(client) = &broadcast.publisher_id else { return Ok(waiting && broadcast.is_cohost && on_air) };
        match streams.get(&broadcast.room_id.to_string()).filter(|s| s.client_id == *client) {
            Some(stream) if waiting && stream.has_picture && on_air => {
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
