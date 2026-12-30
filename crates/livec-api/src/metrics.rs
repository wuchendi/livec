//! Measurements for Prometheus.

use std::{
    collections::HashMap,
    fmt,
    sync::atomic::{AtomicI64, AtomicU64},
    time::Duration,
};

use axum::http::StatusCode;
use prometheus_client::{
    encoding::text::encode,
    metrics::{counter::Counter, family::Family, gauge::Gauge, histogram::Histogram},
    registry::Registry,
};

use crate::{kit::credential::unix_now, modules::broadcast::Status};

type Label = [(&'static str, &'static str); 1];
type Histograms = Family<Label, Histogram, fn() -> Histogram>;

/// Is not rendered while it has no value.
type OptionalGauge = Family<[(&'static str, &'static str); 0], Gauge<u64, AtomicU64>>;

/// What the background work measures.
#[derive(Clone)]
pub struct Background {
    /// Unix seconds of the last complete round of the reconciler, or of the start.
    pub reconciled: Gauge<u64, AtomicU64>,
    /// The same for the cleanup of the recorder.
    pub cleaned: Gauge<u64, AtomicU64>,
    /// Failed attempts to convert a recorded file.
    pub replay_failures: Counter,
    pub replays_waiting: OptionalGauge,
    pub free_bytes: OptionalGauge,
}

impl Default for Background {
    fn default() -> Self {
        let background = Self {
            reconciled: Gauge::default(),
            cleaned: Gauge::default(),
            replay_failures: Counter::default(),
            replays_waiting: Family::default(),
            free_bytes: Family::default(),
        };
        background.reconciled.set(unix_now());
        background.cleaned.set(unix_now());
        background
    }
}

pub struct Metrics {
    registry: Registry,
    requests: Histograms,
    broadcasts: Family<Label, Gauge<i64, AtomicI64>>,
    online: Gauge<i64, AtomicI64>,
    transcodes: Gauge<i64, AtomicI64>,
    playback: Family<Label, Counter<f64, AtomicU64>>,
    first_picture: Histogram,
    refresh: Histogram,
    background: Background,
}

impl Metrics {
    /// `refresh` holds the times that the store measures.
    pub fn new(refresh: Histogram, background: Background) -> Self {
        let requests: Histograms =
            Family::new_with_constructor(|| Histogram::new([0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]));
        let metrics = Self {
            registry: Registry::with_prefix("livec"),
            requests,
            broadcasts: Family::default(),
            online: Gauge::default(),
            transcodes: Gauge::default(),
            playback: Family::default(),
            first_picture: Histogram::new([0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 8.0, 15.0, 30.0]),
            refresh,
            background,
        };
        metrics.registered()
    }

    fn registered(mut self) -> Self {
        let registry = &mut self.registry;
        registry.register("request_seconds", "Time to answer a request, by kind of status", self.requests.clone());
        registry.register("broadcasts", "Broadcasts that have not ended, by status", self.broadcasts.clone());
        registry.register("people_online", "People in rooms, without the owners", self.online.clone());
        registry.register("transcodes", "Lower qualities that are produced now", self.transcodes.clone());
        registry.register("playback_seconds", "Time that players report, playing or stalled", self.playback.clone());
        registry.register("first_picture_seconds", "Time until players show a picture", self.first_picture.clone());
        registry.register("refresh_seconds", "Time to read the rooms into memory", self.refresh.clone());
        let Background { reconciled, cleaned, replay_failures, replays_waiting, free_bytes } = self.background.clone();
        registry.register("reconcile_success_timestamp_seconds", "Last complete reconcile round, or the start", reconciled);
        registry.register("recorder_success_timestamp_seconds", "Last complete cleanup of recordings, or the start", cleaned);
        registry.register("replay_failures", "Failed attempts to convert a recorded file", replay_failures);
        registry.register("replays_waiting", "Ended broadcasts whose recording is not processed", replays_waiting);
        registry.register("recordings_free_bytes", "Free space for recordings", free_bytes);
        self
    }

    pub fn answered(&self, status: StatusCode, time: Duration) {
        let kind = match status.as_u16() {
            500.. => "5xx",
            400.. => "4xx",
            _ => "ok",
        };
        self.requests.get_or_create(&[("status", kind)]).observe(time.as_secs_f64());
    }

    pub fn played(&self, playing: Duration, stalled: Duration, first_picture: Option<Duration>) {
        for (state, time) in [("playing", playing), ("stalled", stalled)] {
            self.playback.get_or_create(&[("state", state)]).inc_by(time.as_secs_f64());
        }
        if let Some(time) = first_picture {
            self.first_picture.observe(time.as_secs_f64());
        }
    }

    /// Gives everything as text, with the state of this moment.
    pub fn render(&self, broadcasts: &HashMap<Status, usize>, online: usize, transcodes: usize) -> Result<String, fmt::Error> {
        let number = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
        for (status, name) in [(Status::Ready, "ready"), (Status::Live, "live"), (Status::Interrupted, "interrupted")] {
            let count = broadcasts.get(&status).copied().unwrap_or_default();
            self.broadcasts.get_or_create(&[("status", name)]).set(number(count));
        }
        self.online.set(number(online));
        self.transcodes.set(number(transcodes));
        let mut text = String::new();
        encode(&mut text, &self.registry)?;
        Ok(text)
    }
}
