//! Boundary to the server that connects the people on stage. A stage is named after its broadcast.

use std::{collections::HashMap, time::Duration};

use livekit_api::{
    access_token::{AccessToken, AccessTokenError, VideoGrants},
    services::{
        ServiceError,
        egress::{
            EgressClient, EgressListFilter, EgressListOptions, EgressOutput, RoomCompositeOptions, encoding::EncodingOptions,
        },
        room::RoomClient,
    },
};
use livekit_protocol::{AudioCodec, EgressStatus, StreamOutput, StreamProtocol, TrackType, VideoCodec, participant_info};
use uuid::Uuid;

pub const HOST: &str = "host";
const TOKEN_LIFETIME: Duration = Duration::from_secs(300);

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

#[derive(Clone, Debug)]
pub struct Person {
    pub identity: String,
    pub is_publishing: bool,
}

pub trait Stage: Send + Sync {
    /// Lists all open stages by name.
    fn stages(&self) -> impl Future<Output = Result<HashMap<String, StageState>, StageError>> + Send;
    fn start_composite(&self, stage: Uuid, rtmp_url: String) -> impl Future<Output = Result<(), StageError>> + Send;
    fn stop_composite(&self, id: &str) -> impl Future<Output = Result<(), StageError>> + Send;
    fn remove(&self, stage: &str, identity: &str) -> impl Future<Output = Result<(), StageError>> + Send;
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

    fn rooms(&self) -> RoomClient {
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
        let grants = VideoGrants { room_join: true, room: stage.to_string(), ..Default::default() };
        Ok(AccessToken::with_api_key(&self.key, &self.secret)
            .with_identity(identity)
            .with_name(name)
            .with_ttl(TOKEN_LIFETIME)
            .with_grants(grants)
            .to_jwt()?)
    }

    /// Mutes the microphone; returns false when the person has none on stage.
    pub async fn mute(&self, stage: Uuid, identity: &str) -> Result<bool, StageError> {
        let (rooms, stage) = (self.rooms(), stage.to_string());
        let people = rooms.list_participants(&stage).await?;
        let tracks = people.into_iter().filter(|p| p.identity == identity).flat_map(|p| p.tracks);
        let mut found = false;
        for track in tracks.filter(|t| t.r#type == TrackType::Audio as i32) {
            rooms.mute_published_track(&stage, identity, &track.sid, true).await?;
            found = true;
        }
        Ok(found)
    }
}

impl Stage for LiveKit {
    async fn stages(&self) -> Result<HashMap<String, StageState>, StageError> {
        let rooms = self.rooms();
        let mut stages = HashMap::new();
        for room in rooms.list_rooms(vec![]).await? {
            let people = rooms.list_participants(&room.name).await?.into_iter();
            // The composite joins as a participant of another kind
            let people = people
                .filter(|p| {
                    p.kind == participant_info::Kind::Standard as i32 && p.state != participant_info::State::Disconnected as i32
                })
                .map(|p| Person { identity: p.identity, is_publishing: !p.tracks.is_empty() })
                .collect();
            stages.insert(room.name, StageState { people, composites: vec![] });
        }
        if !stages.is_empty() {
            let options = EgressListOptions { filter: EgressListFilter::All, active: true, page_token: None };
            for egress in self.egress().list_egress(options).await? {
                let running = [EgressStatus::EgressStarting as i32, EgressStatus::EgressActive as i32].contains(&egress.status);
                if running && let Some(stage) = stages.get_mut(&egress.room_name) {
                    stage.composites.push(egress.egress_id);
                }
            }
        }
        Ok(stages)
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
        Ok(self.rooms().remove_participant(stage, identity).await?)
    }

    async fn close(&self, stage: &str) -> Result<(), StageError> {
        Ok(self.rooms().delete_room(stage).await?)
    }
}
