//! Who watches through a connection to the media server, which does not tell for whom an address was made.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use uuid::Uuid;

use crate::{kit::stream::Stream, modules::room::Holder, servers::srs::Player};

/// The media server may list a player only a moment after its callback.
const UNLISTED: Duration = Duration::from_secs(10);

struct Connection {
    /// Room and holder; missing for a transcode, which the service itself lets in.
    viewer: Option<(Uuid, Holder)>,
    since: Instant,
}

/// Connections by client id. A restart of the service forgets them.
#[derive(Default)]
pub(crate) struct Players(Mutex<HashMap<String, Connection>>);

impl Players {
    fn connections(&self) -> MutexGuard<'_, HashMap<String, Connection>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn add(&self, client: &str, room: Uuid, holder: Holder) {
        self.insert(client, Some((room, holder)));
    }

    pub fn add_transcode(&self, client: &str) {
        self.insert(client, None);
    }

    fn insert(&self, client: &str, viewer: Option<(Uuid, Holder)>) {
        self.connections().insert(client.to_owned(), Connection { viewer, since: Instant::now() });
    }

    pub fn is_empty(&self) -> bool {
        self.connections().is_empty()
    }

    /// Gives room and holder of the listed viewers and forgets those that are gone. An unknown one counts as a guest without a
    /// pass, unless it just connected.
    pub fn identify(&self, listed: &[Player]) -> Vec<(String, (Uuid, Holder))> {
        self.identify_at(listed, Instant::now())
    }

    fn identify_at(&self, listed: &[Player], now: Instant) -> Vec<(String, (Uuid, Holder))> {
        let ids: HashSet<&str> = listed.iter().map(|player| player.client_id.as_str()).collect();
        let mut connections = self.connections();
        connections
            .retain(|id, connection| ids.contains(id.as_str()) || now.saturating_duration_since(connection.since) < UNLISTED);
        let identified = listed.iter().filter_map(|player| {
            let unknown = || player.is_settled.then_some((player.stream.parse::<Stream>().ok()?.room, Holder::default()));
            let viewer = connections.get(&player.client_id).map_or_else(unknown, |known| known.viewer.clone());
            Some((player.client_id.clone(), viewer?))
        });
        identified.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgets_players_that_are_gone_but_not_new_ones() {
        let players = Players::default();
        let (room, holder) = (Uuid::new_v4(), Holder { user: Some(Uuid::new_v4()), entry: None });
        let listed = |id: &str, is_settled| Player { client_id: id.into(), stream: room.to_string(), is_settled };
        let later = |seconds| Instant::now() + Duration::from_secs(seconds);
        let (known, unknown) = ((room, holder.clone()), (room, Holder::default()));
        players.add("a", room, holder);

        assert!(players.identify_at(&[], later(1)).is_empty());
        let answer = players.identify_at(&[listed("a", false), listed("b", true), listed("c", false)], later(60));
        assert_eq!(answer, [("a".into(), known), ("b".into(), unknown)], "one that just connected is left alone");
        assert!(!players.is_empty());
        players.identify_at(&[listed("b", true)], later(60));
        assert!(players.is_empty());
    }

    #[test]
    fn viewers_of_lower_qualities_belong_to_the_room_and_transcodes_to_nobody() {
        let players = Players::default();
        let room = Uuid::new_v4();
        let listed = |id: &str, stream: String| Player { client_id: id.into(), stream, is_settled: true };
        players.add_transcode("ffmpeg");
        let answer = players.identify(&[listed("ffmpeg", room.to_string()), listed("viewer", format!("{room}-720"))]);
        assert_eq!(answer, [("viewer".into(), (room, Holder::default()))]);
    }
}
