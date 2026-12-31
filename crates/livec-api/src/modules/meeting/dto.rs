//! Requests and answers about meetings.

use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use super::{repo::Meeting, service::Session};
use crate::modules::account::User;

#[derive(Serialize)]
pub struct MeetingDetail {
    id: Uuid,
    name: String,
    /// Username; missing when the user was deleted.
    creator: Option<String>,
    can_manage: bool,
    has_password: bool,
    /// This user has to enter the password before joining.
    needs_password: bool,
    /// Somebody is there.
    has_people: bool,
    /// Missing for somebody without an account who has not entered a name yet.
    me: Option<User>,
}

impl MeetingDetail {
    pub fn new(meeting: Meeting, me: Option<User>, can_manage: bool, needs_password: bool) -> Self {
        Self {
            id: meeting.id,
            name: meeting.name,
            creator: meeting.creator,
            can_manage,
            has_password: meeting.password_hash.is_some(),
            needs_password,
            has_people: meeting.has_people,
            me,
        }
    }
}

/// What the page of a meeting asks for all the time.
#[derive(Serialize)]
pub struct SessionDetail {
    host_id: Option<Uuid>,
    is_locked: bool,
    /// Who may share the screen.
    screen_id: Option<Uuid>,
    /// Who came first is first.
    people: Vec<PersonDetail>,
}

#[derive(Serialize)]
struct PersonDetail {
    id: Uuid,
    name: String,
    joined_ms: i64,
    /// Without an account.
    is_guest: bool,
    /// The host can remove this person.
    is_removable: bool,
}

impl From<Session> for SessionDetail {
    fn from(session: Session) -> Self {
        let people = session.people.iter().map(|person| PersonDetail {
            id: person.id,
            name: person.name.clone(),
            joined_ms: person.joined_ms,
            is_guest: person.is_guest,
            is_removable: session.is_removable(person),
        });
        Self { people: people.collect(), host_id: session.host_id, is_locked: session.is_locked, screen_id: session.screen_id }
    }
}

#[derive(Deserialize)]
pub struct NewMeeting {
    pub name: String,
    pub password: Option<String>,
}

/// Missing fields stay as they are.
#[derive(Deserialize)]
pub struct MeetingChange {
    pub name: Option<String>,
    /// A new password, or `null` for none.
    #[serde(default, deserialize_with = "given")]
    pub password: Option<Option<String>>,
}

/// Tells `null` from a missing field.
fn given<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

#[derive(Deserialize)]
pub struct Entry {
    pub password: String,
}

#[derive(Deserialize)]
pub struct GuestName {
    pub name: String,
}

#[derive(Deserialize)]
pub struct SessionChange {
    pub is_locked: Option<bool>,
    pub host_id: Option<Uuid>,
}
