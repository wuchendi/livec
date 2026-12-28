//! Limits how often something may happen, in memory.

use std::{
    collections::{HashMap, VecDeque},
    hash::Hash,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Allows `limit` events per key within any `window`.
pub struct RateLimiter<K> {
    limit: usize,
    window: Duration,
    events: Mutex<HashMap<K, VecDeque<Instant>>>,
}

impl<K: Eq + Hash> RateLimiter<K> {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self { limit, window, events: Mutex::default() }
    }

    /// Counts an event unless the limit is reached.
    pub fn allow(&self, key: K) -> bool {
        self.allow_at(key, Instant::now())
    }

    fn allow_at(&self, key: K, now: Instant) -> bool {
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        events.retain(|_, times| {
            while times.front().is_some_and(|t| now.duration_since(*t) >= self.window) {
                times.pop_front();
            }
            !times.is_empty()
        });
        let times = events.entry(key).or_default();
        let is_allowed = times.len() < self.limit;
        if is_allowed {
            times.push_back(now);
        }
        is_allowed
    }

    /// Uncounts the latest event.
    pub fn take_back(&self, key: &K) {
        if let Some(times) = self.events.lock().unwrap_or_else(PoisonError::into_inner).get_mut(key) {
            times.pop_back();
        }
    }
}

/// The longest pause that `Pace` can keep.
pub const MAX_PAUSE: Duration = Duration::from_secs(300);

/// Keeps a pause between the events of a key. The pause may change at any time.
pub struct Pace<K>(Mutex<HashMap<K, Instant>>);

impl<K> Default for Pace<K> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Eq + Hash> Pace<K> {
    pub fn allow(&self, key: K, pause: Duration) -> bool {
        self.allow_at(key, pause, Instant::now())
    }

    fn allow_at(&self, key: K, pause: Duration, now: Instant) -> bool {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        last.retain(|_, at| now.duration_since(*at) < MAX_PAUSE);
        if last.get(&key).is_some_and(|at| now.duration_since(*at) < pause) {
            return false;
        }
        last.insert(key, now);
        true
    }
}

/// Allows `limit` open connections per key.
pub struct ConnectionLimiter<K> {
    limit: usize,
    places: Mutex<HashMap<K, Arc<Semaphore>>>,
}

impl<K: Eq + Hash> ConnectionLimiter<K> {
    pub fn new(limit: usize) -> Self {
        Self { limit, places: Mutex::default() }
    }

    /// Takes a place until the result is dropped. Gives nothing when all are taken.
    pub fn take(&self, key: K) -> Option<OwnedSemaphorePermit> {
        let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        places.retain(|_, free| free.available_permits() < self.limit);
        let free = places.entry(key).or_insert_with(|| Arc::new(Semaphore::new(self.limit)));
        free.clone().try_acquire_owned().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_a_number_of_events_per_window() {
        let limiter = RateLimiter::new(2, Duration::from_secs(10));
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        assert!(limiter.allow_at("a", at(0)));
        assert!(limiter.allow_at("a", at(5)));
        assert!(!limiter.allow_at("a", at(9)));
        assert!(limiter.allow_at("b", at(9)));
        // Refused events do not extend the wait
        assert!(limiter.allow_at("a", at(10)));
        assert!(!limiter.allow_at("a", at(14)));
        limiter.take_back(&"a");
        assert!(limiter.allow_at("a", at(14)));
        assert!(!limiter.allow_at("a", at(14)));
    }

    #[test]
    fn keeps_a_pause_that_can_change() {
        let pace = Pace::default();
        let start = Instant::now();
        let allow = |key, pause, at| pace.allow_at(key, Duration::from_secs(pause), start + Duration::from_secs(at));
        assert!(allow("a", 30, 0));
        assert!(allow("b", 30, 1));
        assert!(!allow("a", 30, 29));
        assert!(allow("a", 10, 29));
        assert!(!allow("a", 300, 300));
        assert!(allow("a", 300, 329));
    }

    #[test]
    fn frees_the_place_of_a_closed_connection() {
        let limiter = ConnectionLimiter::new(2);
        let first = limiter.take("a");
        let second = limiter.take("a");
        assert!(first.is_some() && second.is_some());
        assert!(limiter.take("a").is_none());
        assert!(limiter.take("b").is_some());
        drop(first);
        assert!(limiter.take("a").is_some());
    }
}
