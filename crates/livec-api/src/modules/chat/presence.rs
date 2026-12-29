//! Who is in a room, told by the open chat connections of this process.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use uuid::Uuid;

/// Clients reconnect every few minutes; until then they still count.
const LINGER: Duration = Duration::from_secs(5);

struct Person {
    connections: usize,
    /// When the last connection opened or closed.
    changed: Instant,
}

impl Person {
    fn is_there(&self, now: Instant) -> bool {
        self.connections > 0 || now.duration_since(self.changed) < LINGER
    }
}

/// People by room and user, or fingerprint of a guest.
#[derive(Clone, Default)]
pub struct Presence(Arc<Mutex<HashMap<(Uuid, Uuid), Person>>>);

/// Somebody is in a room until this is dropped.
pub struct Stay {
    presence: Presence,
    key: (Uuid, Uuid),
}

impl Drop for Stay {
    fn drop(&mut self) {
        if let Some(person) = self.presence.people().get_mut(&self.key) {
            person.connections -= 1;
            person.changed = Instant::now();
        }
    }
}

impl Presence {
    fn people(&self) -> MutexGuard<'_, HashMap<(Uuid, Uuid), Person>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn enter(&self, room: Uuid, user: Uuid) -> Stay {
        let (now, key) = (Instant::now(), (room, user));
        let mut people = self.people();
        people.retain(|_, person| person.is_there(now));
        let person = people.entry(key).or_insert(Person { connections: 0, changed: now });
        person.connections += 1;
        person.changed = now;
        Stay { presence: self.clone(), key }
    }

    /// The number of people by room; rooms without any are missing.
    pub fn count(&self) -> HashMap<Uuid, usize> {
        self.count_at(Instant::now())
    }

    fn count_at(&self, now: Instant) -> HashMap<Uuid, usize> {
        let mut counts = HashMap::new();
        for ((room, _), person) in self.people().iter() {
            if person.is_there(now) {
                *counts.entry(*room).or_default() += 1;
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_every_user_once_until_shortly_after_the_last_connection() {
        let presence = Presence::default();
        let (room, ann, bob) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let count = |seconds| presence.count_at(Instant::now() + Duration::from_secs(seconds)).get(&room).copied();
        assert_eq!(count(0), None);
        let first = presence.enter(room, ann);
        let second = presence.enter(room, ann);
        let _bob = presence.enter(room, bob);
        let _elsewhere = presence.enter(Uuid::new_v4(), bob);
        assert_eq!(count(0), Some(2));
        drop(first);
        assert_eq!(count(60), Some(2));
        drop(second);
        assert_eq!(count(0), Some(2), "may be reconnecting");
        assert_eq!(count(60), Some(1));
    }
}
