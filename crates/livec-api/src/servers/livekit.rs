//! Boundary to the server that connects the people on stage and in meetings. Its rooms are named after the broadcast or, for
//! a session of a meeting, by `meeting_room`.

use std::{collections::HashMap, time::Duration};

use livekit_api::{
    access_token::{AccessToken, AccessTokenError, VideoGrants},
    services::{
        ServiceError,
        egress::{
            EgressClient, EgressListFilter, EgressListOptions, EgressOutput, RoomCompositeOptions, encoding::EncodingOptions,
        },
        room::{RoomClient, UpdateParticipantOptions},
    },
};
use livekit_protocol::{
    AudioCodec, EgressStatus, ParticipantInfo, ParticipantPermission, StreamOutput, StreamProtocol, TrackSource, TrackType,
    VideoCodec, participant_info,
};
use uuid::Uuid;

use crate::modules::account::User;

pub const HOST: &str = "host";
const TOKEN_LIFETIME: Duration = Duration::from_secs(300);
const MEETING_PREFIX: &str = "meeting-";

/// Name of the room for a session of a meeting.
pub fn meeting_room(session: Uuid) -> String {
    format!("{MEETING_PREFIX}{session}")
}

/// All other rooms are stages.
pub fn is_meeting(room: &str) -> bool {
    room.starts_with(MEETING_PREFIX)
}

/// What somebody in a meeting may publish, with the names in tokens.
fn meeting_sources(may_share: bool) -> impl Iterator<Item = (TrackSource, &'static str)> {
    let sources = [
        (TrackSource::Camera, "camera"),
        (TrackSource::Microphone, "microphone"),
        (TrackSource::ScreenShare, "screen_share"),
        (TrackSource::ScreenShareAudio, "screen_share_audio"),
    ];
    sources.into_iter().take(if may_share { 4 } else { 2 })
}

#[derive(Debug, thiserror::Error)]
pub enum StageError {
    #[error("stage server request failed: {0}")]
    Request(#[from] ServiceError),
    #[error("stage token: {0}")]
    Token(#[from] AccessTokenError),
    #[error("stage server is down")]
    Unavailable,
}

#[derive(Clone, Debug, Default)]
pub struct StageState {
    pub people: Vec<Person>,
    /// Composites that the server believes to be running. One that crashed stays listed.
    pub composites: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Person {
    pub identity: String,
    pub is_publishing: bool,
    pub shares_screen: bool,
    /// Has the right to share a screen because of `allow_screen`.
    pub may_share: bool,
}

pub trait Stage: Send + Sync {
    /// Lists the people in all open rooms by name, for stages and meetings.
    fn rooms(&self) -> impl Future<Output = Result<HashMap<String, Vec<Person>>, StageError>> + Send;
    /// Lists the running composites, each with the name of its stage.
    fn composites(&self) -> impl Future<Output = Result<Vec<(String, String)>, StageError>> + Send;
    fn start_composite(&self, stage: Uuid, rtmp_url: String) -> impl Future<Output = Result<(), StageError>> + Send;
    fn stop_composite(&self, id: &str) -> impl Future<Output = Result<(), StageError>> + Send;
    fn remove(&self, stage: &str, identity: &str) -> impl Future<Output = Result<(), StageError>> + Send;
    /// Gives somebody in a meeting the right to share a screen, or takes it away together with the screen.
    fn allow_screen(&self, room: &str, identity: &str, is_allowed: bool) -> impl Future<Output = Result<(), StageError>> + Send;
    fn close(&self, stage: &str) -> impl Future<Output = Result<(), StageError>> + Send;
}

#[derive(Clone)]
pub struct LiveKit {
    key: String,
    secret: String,
    url: String,
}

impl LiveKit {
    pub fn new(url: String, key: String, secret: String) -> Self {
        Self { key, secret, url }
    }

    fn client(&self) -> RoomClient {
        RoomClient::with_api_key(&self.url, &self.key, &self.secret)
            .with_failover(false)
            .with_request_timeout(Duration::from_secs(3))
    }

    /// Starting a composite waits for the worker to accept it, so it gets more time.
    fn egress(&self) -> EgressClient {
        EgressClient::with_api_key(&self.url, &self.key, &self.secret)
            .with_failover(false)
            .with_request_timeout(Duration::from_secs(8))
    }

    pub fn token(&self, stage: Uuid, identity: &str, name: &str) -> Result<String, StageError> {
        self.sign(identity, name, VideoGrants { room_join: true, room: stage.to_string(), ..Default::default() })
    }

    /// Lets the user into a session, without messages and changes of the own data.
    pub fn meeting_token(&self, session: Uuid, user: &User, may_share: bool) -> Result<String, StageError> {
        let grants = VideoGrants {
            room_join: true,
            room: meeting_room(session),
            can_publish_sources: meeting_sources(may_share).map(|(_, name)| name.into()).collect(),
            can_publish_data: Some(false),
            can_update_own_metadata: Some(false),
            ..Default::default()
        };
        self.sign(&user.id.to_string(), &user.username, grants)
    }

    fn sign(&self, identity: &str, name: &str, grants: VideoGrants) -> Result<String, StageError> {
        Ok(AccessToken::with_api_key(&self.key, &self.secret)
            .with_identity(identity)
            .with_name(name)
            .with_ttl(TOKEN_LIFETIME)
            .with_grants(grants)
            .to_jwt()?)
    }

    /// Mutes the microphone; returns false when the person has none in this room.
    pub async fn mute(&self, room: &str, identity: &str) -> Result<bool, StageError> {
        let rooms = self.client();
        let people = rooms.list_participants(room).await?;
        let tracks = people.into_iter().filter(|p| p.identity == identity).flat_map(|p| p.tracks);
        let mut found = false;
        for track in tracks.filter(|t| t.r#type == TrackType::Audio as i32 && t.source != TrackSource::ScreenShareAudio as i32) {
            rooms.mute_published_track(room, identity, &track.sid, true).await?;
            found = true;
        }
        Ok(found)
    }
}

impl From<ParticipantInfo> for Person {
    fn from(person: ParticipantInfo) -> Self {
        let screen = TrackSource::ScreenShare as i32;
        Self {
            is_publishing: !person.tracks.is_empty(),
            shares_screen: person.tracks.iter().any(|track| track.source == screen),
            may_share: person.permission.is_some_and(|permission| permission.can_publish_sources.contains(&screen)),
            identity: person.identity,
        }
    }
}

impl Stage for LiveKit {
    async fn rooms(&self) -> Result<HashMap<String, Vec<Person>>, StageError> {
        let client = self.client();
        let mut rooms = HashMap::new();
        for room in client.list_rooms(vec![]).await? {
            let people = client.list_participants(&room.name).await?.into_iter();
            // The composite joins as a participant of another kind
            let people = people.filter(|p| {
                p.kind == participant_info::Kind::Standard as i32 && p.state != participant_info::State::Disconnected as i32
            });
            rooms.insert(room.name, people.map(Person::from).collect());
        }
        Ok(rooms)
    }

    async fn composites(&self) -> Result<Vec<(String, String)>, StageError> {
        let options = EgressListOptions { filter: EgressListFilter::All, active: true, page_token: None };
        let running = [EgressStatus::EgressStarting as i32, EgressStatus::EgressActive as i32];
        let listed = self.egress().list_egress(options).await?.into_iter();
        Ok(listed.filter(|egress| running.contains(&egress.status)).map(|egress| (egress.room_name, egress.egress_id)).collect())
    }

    async fn start_composite(&self, stage: Uuid, rtmp_url: String) -> Result<(), StageError> {
        let output = StreamOutput { protocol: StreamProtocol::Rtmp as i32, urls: vec![rtmp_url], ..Default::default() };
        let encoding = EncodingOptions {
            video_codec: VideoCodec::H264Main,
            video_bitrate: 4000,
            // Keeps HLS segments short
            keyframe_interval: 2.0,
            audio_codec: AudioCodec::Aac,
            audio_frequency: 48000,
            ..Default::default()
        };
        let options = RoomCompositeOptions { layout: "grid".into(), encoding, ..Default::default() };
        self.egress().start_room_composite_egress(&stage.to_string(), vec![EgressOutput::Stream(output)], options).await?;
        Ok(())
    }

    async fn stop_composite(&self, id: &str) -> Result<(), StageError> {
        self.egress().stop_egress(id).await?;
        Ok(())
    }

    async fn remove(&self, stage: &str, identity: &str) -> Result<(), StageError> {
        Ok(self.client().remove_participant(stage, identity).await?)
    }

    async fn allow_screen(&self, room: &str, identity: &str, is_allowed: bool) -> Result<(), StageError> {
        let permission = ParticipantPermission {
            can_subscribe: true,
            can_publish: true,
            can_publish_sources: meeting_sources(is_allowed).map(|(source, _)| source as i32).collect(),
            ..Default::default()
        };
        let options = UpdateParticipantOptions { permission: Some(permission), ..Default::default() };
        self.client().update_participant(room, identity, options).await?;
        Ok(())
    }

    async fn close(&self, stage: &str) -> Result<(), StageError> {
        Ok(self.client().delete_room(stage).await?)
    }
}
