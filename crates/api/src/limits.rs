//! Limits how often something may happen, in memory.

use std::{
    collections::{HashMap, VecDeque},
    hash::Hash,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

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

    pub fn forget(&self, key: &K) {
        self.events.lock().unwrap_or_else(PoisonError::into_inner).remove(key);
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
        limiter.forget(&"a");
        assert!(limiter.allow_at("a", at(14)));
    }
}
