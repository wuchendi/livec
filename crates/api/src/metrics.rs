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

use crate::store::Status;

type Label = [(&'static str, &'static str); 1];
type Histograms = Family<Label, Histogram, fn() -> Histogram>;

pub struct Metrics {
    registry: Registry,
    requests: Histograms,
    broadcasts: Family<Label, Gauge<i64, AtomicI64>>,
    online: Gauge<i64, AtomicI64>,
    playback: Family<Label, Counter<f64, AtomicU64>>,
    first_picture: Histogram,
    refresh: Histogram,
}

impl Metrics {
    /// `refresh` holds the times that the store measures.
    pub fn new(refresh: Histogram) -> Self {
        let requests: Histograms =
            Family::new_with_constructor(|| Histogram::new([0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]));
        let metrics = Self {
            registry: Registry::with_prefix("livec"),
            requests,
            broadcasts: Family::default(),
            online: Gauge::default(),
            playback: Family::default(),
            first_picture: Histogram::new([0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 8.0, 15.0, 30.0]),
            refresh,
        };
        metrics.registered()
    }

    fn registered(mut self) -> Self {
        let registry = &mut self.registry;
        registry.register("request_seconds", "Time to answer a request, by kind of status", self.requests.clone());
        registry.register("broadcasts", "Broadcasts that have not ended, by status", self.broadcasts.clone());
        registry.register("people_online", "People in rooms, without the owners", self.online.clone());
        registry.register("playback_seconds", "Time that players report, playing or stalled", self.playback.clone());
        registry.register("first_picture_seconds", "Time until players show a picture", self.first_picture.clone());
        registry.register("refresh_seconds", "Time to read the rooms into memory", self.refresh.clone());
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
    pub fn render(&self, broadcasts: &HashMap<Status, usize>, online: usize) -> Result<String, fmt::Error> {
        let number = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
        for (status, name) in [(Status::Ready, "ready"), (Status::Live, "live"), (Status::Interrupted, "interrupted")] {
            let count = broadcasts.get(&status).copied().unwrap_or_default();
            self.broadcasts.get_or_create(&[("status", name)]).set(number(count));
        }
        self.online.set(number(online));
        let mut text = String::new();
        encode(&mut text, &self.registry)?;
        Ok(text)
    }
}
