//! Requests and answers about rooms.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Access, Announcement, Mode, Room};
use crate::{
    kit::credential::unix_ms,
    modules::{
        account::User,
        broadcast::{EndReason, Status},
    },
};

#[derive(Serialize)]
pub struct RoomSummary {
    id: Uuid,
    name: String,
    mode: Mode,
    access: Access,
    description: String,
    /// How long people wait between two messages.
    chat_pause_seconds: i32,
    /// People in the room, without the owner.
    online: usize,
    status: Option<Status>,
    end_reason: Option<EndReason>,
    live_ms: Option<i64>,
    announcement: Option<Announcement>,
    /// Address of the picture, for those who may enter. Changes with the picture.
    cover: Option<String>,
    /// It has a cover of its own, for those who manage the room.
    has_cover: bool,
    can_manage: bool,
    /// Username, for those who manage the room.
    owner: Option<String>,
}

impl RoomSummary {
    pub fn new(room: Room, user: Option<&User>, online: &HashMap<Uuid, usize>, cover: Option<String>) -> Self {
        let can_manage = user.is_some_and(|user| user.can_manage(room.owner_id));
        Self {
            announcement: room.announcement(unix_ms()),
            cover,
            has_cover: can_manage && room.cover.is_some(),
            id: room.id,
            name: room.name,
            mode: room.mode,
            access: room.access,
            description: room.description,
            chat_pause_seconds: room.chat_pause_seconds,
            online: online.get(&room.id).copied().unwrap_or_default(),
            status: room.status,
            end_reason: room.end_reason,
            live_ms: room.live_ms,
            can_manage,
            owner: room.owner.filter(|_| can_manage),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// What the start page shows.
    #[default]
    Watch,
    /// The rooms of the user.
    Own,
    /// Every room, for admins.
    All,
}

#[derive(Deserialize)]
pub struct Listing {
    #[serde(default)]
    pub scope: Scope,
}

#[derive(Deserialize)]
pub struct NewRoom {
    pub name: String,
    pub mode: Mode,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub access: Access,
    pub password: Option<String>,
}

#[derive(Deserialize)]
pub struct RoomChange {
    pub name: Option<String>,
    pub mode: Option<Mode>,
    pub description: Option<String>,
    pub chat_pause_seconds: Option<i32>,
    pub access: Option<Access>,
    /// A new password, for a room that has one or gets `access` with it.
    pub password: Option<String>,
}

#[derive(Deserialize)]
pub struct NewAnnouncement {
    pub at_ms: i64,
    pub text: Option<String>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub password: String,
}

#[derive(Deserialize)]
pub struct Invitation {
    pub username: String,
}
