//! Who may enter a room.

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::Room;
use crate::{
    app::App,
    error::ApiError,
    kit::{client::Client, credential::hash},
    modules::{
        account::{User, is_password},
        audit::Subject,
    },
    store::{Result, Store},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Access {
    /// For everybody who has the link.
    #[default]
    Open,
    /// For everybody who knows the password.
    Password,
    /// For invited users.
    Private,
}

/// What a viewer has to enter with. A guest in an open room has nothing. It says nothing secret, so addresses may hold it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Holder {
    pub user: Option<Uuid>,
    /// `Room::entry` of the password that the viewer knew.
    pub entry: Option<String>,
}

impl Holder {
    /// The parameters of an address, each with a leading `&`.
    pub fn to_query(&self) -> String {
        let user = self.user.map(|user| format!("&user={user}"));
        let entry = self.entry.as_ref().map(|entry| format!("&entry={entry}"));
        [user, entry].into_iter().flatten().collect()
    }
}

impl Room {
    /// Names the current password without telling it: a short hash of its salted hash.
    pub fn entry(&self) -> Option<String> {
        self.password_hash.as_ref().map(|password| hex::encode(&hash(password)[..8]))
    }

    /// The one rule for everything in a room. `user` is the user of the holder as stored now, and missing when that one is
    /// banned or deleted.
    pub fn admit(&self, holder: &Holder, user: Option<&User>) -> std::result::Result<(), ApiError> {
        if user.is_some_and(|user| user.can_manage(self.owner_id)) {
            return Ok(());
        }
        let is_gone = holder.user.is_some() && user.is_none();
        match self.access {
            Access::Open => Ok(()),
            Access::Password if !is_gone && holder.entry.is_some() && holder.entry == self.entry() => Ok(()),
            Access::Password => Err(ApiError::ROOM_PASSWORD),
            Access::Private if user.is_some_and(|user| self.invited.contains(&user.id)) => Ok(()),
            Access::Private => Err(ApiError::ROOM_PRIVATE),
        }
    }

    pub(crate) fn has_same_access(&self, other: &Self) -> bool {
        let rule = |room: &Self| (room.access, room.owner_id);
        rule(self) == rule(other) && self.password_hash == other.password_hash && self.invited == other.invited
    }
}

impl Store {
    /// Applies the rule to holders that came in earlier, each with its room. Users are read, with one query, only when the
    /// rule needs them, so never for open rooms.
    pub(crate) async fn admitted(&self, holders: &[(Uuid, Holder)]) -> Result<Vec<bool>> {
        let rooms = self.memory();
        let is_admitted = |(id, holder): &(Uuid, Holder), user: Option<&User>| {
            rooms.iter().find(|room| room.id == *id).is_some_and(|room| room.admit(holder, user).is_ok())
        };
        let unsure = holders.iter().filter(|held| !is_admitted(held, None));
        let ids: Vec<Uuid> = unsure.filter_map(|(_, holder)| holder.user).collect();
        let users = if ids.is_empty() { Default::default() } else { self.users_by_id(&ids).await? };
        Ok(holders.iter().map(|held| is_admitted(held, held.1.user.and_then(|id| users.get(&id)))).collect())
    }

    pub(crate) async fn admits(&self, room: Uuid, holder: &Holder) -> Result<bool> {
        Ok(self.admitted(&[(room, holder.clone())]).await? == [true])
    }
}

impl App {
    /// Gives a pass for the right password. Too many wrong ones pause the network of the client for a while.
    pub(super) async fn enter(&self, room: &Room, password: &str, user: Option<&User>) -> std::result::Result<String, ApiError> {
        let Some(password_hash) = &room.password_hash else { return Err(ApiError::conflict("no_room_password")) };
        let refuse = async |reason| {
            self.store.audit(user, "room.refuse_password", Subject::room(room.id).with(json!({ "reason": reason }))).await
        };
        let network = Client::current().network();
        // Counting before the check also stops many attempts at once
        if !self.entry_limit.allow(network) {
            if self.entry_notice.allow(network) {
                refuse("too_many_passwords").await;
            }
            return Err(ApiError::too_many("too_many_passwords"));
        }
        if !is_password(password, password_hash.clone()).await? {
            refuse("wrong_password").await;
            return Err(ApiError::invalid("wrong_room_password"));
        }
        self.entry_limit.take_back(&network);
        Ok(self.signer.pass(room.id, password_hash))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{account::Role, room::Mode};

    fn user(role: Role) -> User {
        User { id: Uuid::new_v4(), username: "u".into(), role }
    }

    #[test]
    fn the_rule() {
        let (owner, admin) = (user(Role::Streamer), user(Role::Admin));
        let (invited, viewer, streamer) = (user(Role::Viewer), user(Role::Viewer), user(Role::Streamer));
        let mut room = Room {
            id: Uuid::new_v4(),
            name: String::new(),
            mode: Mode::Standard,
            access: Access::Open,
            password_hash: None,
            invited: vec![invited.id],
            description: String::new(),
            chat_pause_seconds: 0,
            announced_ms: None,
            announcement: String::new(),
            is_reminded: false,
            cover: None,
            owner_id: Some(owner.id),
            owner: None,
            broadcast_id: None,
            status: None,
            end_reason: None,
            live_ms: None,
        };
        let admits = |room: &Room, user: Option<&User>, entry: Option<String>| {
            room.admit(&Holder { user: user.map(|user| user.id), entry }, user).map_err(|error| error.to_string())
        };
        for user in [None, Some(&viewer), Some(&invited)] {
            assert_eq!(admits(&room, user, None), Ok(()));
        }

        (room.access, room.password_hash) = (Access::Password, Some("old".into()));
        let old = room.entry();
        room.password_hash = Some("new".into());
        for user in [None, Some(&viewer), Some(&invited), Some(&streamer)] {
            assert_eq!(admits(&room, user, None), Err("room_password".into()));
            assert_eq!(admits(&room, user, old.clone()), Err("room_password".into()));
            assert_eq!(admits(&room, user, room.entry()), Ok(()));
        }
        let gone = Holder { user: Some(viewer.id), entry: room.entry() };
        assert!(room.admit(&gone, None).is_err(), "banned or deleted");

        (room.access, room.password_hash) = (Access::Private, None);
        for user in [None, Some(&viewer), Some(&streamer)] {
            assert_eq!(admits(&room, user, old.clone()), Err("room_private".into()));
        }
        assert_eq!(admits(&room, Some(&invited), None), Ok(()));

        for access in [Access::Open, Access::Password, Access::Private] {
            room.access = access;
            for user in [&owner, &admin] {
                assert_eq!(admits(&room, Some(user), None), Ok(()), "{access:?}");
            }
        }
        let former = User { role: Role::Viewer, ..owner };
        assert!(admits(&room, Some(&former), None).is_err(), "no longer a streamer");
    }
}
