//! Boundary to the server that delivers streams to the audience.

use std::{collections::HashMap, time::Duration};

use reqwest::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("media server request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("media server returned an unusable answer: {0}")]
    Answer(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveStream {
    pub client_id: String,
    /// Of the picture in pixels, once there is one.
    pub short_side: Option<u32>,
}

/// A lower quality that FFmpeg publishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transcoded {
    pub has_picture: bool,
    pub viewers: usize,
}

/// A connection that watches a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub client_id: String,
    pub stream: String,
    /// Connected long enough ago that its callback has been answered.
    pub is_settled: bool,
}

/// The newest complete HLS segment of a broadcast, which begins with a keyframe.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub url: String,
    pub duration: Duration,
}

pub trait Delivery: Send + Sync {
    /// Lists broadcasts that have a publisher, by stream name.
    fn live_streams(&self) -> impl Future<Output = Result<HashMap<String, LiveStream>, MediaError>> + Send;
    /// Lists lower qualities that are published, by stream name.
    fn transcodes(&self) -> impl Future<Output = Result<HashMap<String, Transcoded>, MediaError>> + Send;
    fn players(&self) -> impl Future<Output = Result<Vec<Player>, MediaError>> + Send;
    /// Gives nothing until there is one.
    fn last_segment(&self, room: Uuid) -> impl Future<Output = Result<Option<Segment>, MediaError>> + Send;
    fn disconnect(&self, client_id: &str) -> impl Future<Output = Result<(), MediaError>> + Send;
}

/// More than the service needs to answer a callback.
const SETTLED_SECONDS: f64 = 3.0;

#[derive(Clone)]
pub struct Srs {
    base_url: String,
    client: reqwest::Client,
}

#[derive(Deserialize)]
struct StreamList {
    code: i64,
    total: usize,
    streams: Vec<SrsStream>,
}

#[derive(Deserialize)]
struct SrsStream {
    name: String,
    app: String,
    /// Players and the publisher.
    clients: usize,
    publish: SrsPublish,
    video: Option<SrsVideo>,
}

#[derive(Deserialize)]
struct SrsPublish {
    active: bool,
    cid: Option<String>,
}

#[derive(Deserialize)]
struct SrsVideo {
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
}

#[derive(Deserialize)]
struct ClientList {
    code: i64,
    total: usize,
    clients: Vec<SrsClient>,
}

#[derive(Deserialize)]
struct SrsClient {
    id: String,
    /// Of its stream.
    name: String,
    publish: bool,
    /// Seconds since it connected.
    alive: f64,
}

impl Srs {
    pub fn new(base_url: String) -> Result<Self, MediaError> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).build()?;
        Ok(Self { base_url, client })
    }

    /// Lists the streams of an app that have a publisher.
    async fn published(&self, app: &str) -> Result<impl Iterator<Item = SrsStream>, MediaError> {
        let url = format!("{}/api/v1/streams/?count=10000", self.base_url);
        let list: StreamList = self.client.get(url).send().await?.error_for_status()?.json().await?;
        if list.code != 0 || list.streams.len() < list.total {
            return Err(MediaError::Answer(format!("code {}, {} of {} streams", list.code, list.streams.len(), list.total)));
        }
        Ok(list.streams.into_iter().filter(move |s| s.publish.active && s.app == app))
    }
}

/// Gives the duration in seconds and the name of the last segment in a playlist.
fn last_entry(playlist: &str) -> Option<(f64, &str)> {
    let mut lines = playlist.lines().rev().skip_while(|line| line.is_empty() || line.starts_with('#'));
    let name = lines.next()?;
    let seconds = lines.next()?.strip_prefix("#EXTINF:")?.split(',').next()?.parse().ok()?;
    Some((seconds, name))
}

impl SrsStream {
    fn short_side(&self) -> Option<u32> {
        self.video.as_ref().map(|v| v.width.min(v.height)).filter(|side| *side > 0)
    }
}

impl Delivery for Srs {
    async fn live_streams(&self) -> Result<HashMap<String, LiveStream>, MediaError> {
        let streams = self.published("live").await?;
        Ok(streams
            .filter_map(|s| {
                let short_side = s.short_side();
                Some((s.name, LiveStream { client_id: s.publish.cid?, short_side }))
            })
            .collect())
    }

    async fn transcodes(&self) -> Result<HashMap<String, Transcoded>, MediaError> {
        let streams = self.published("low").await?;
        Ok(streams
            .map(|s| {
                let transcoded = Transcoded { has_picture: s.short_side().is_some(), viewers: s.clients.saturating_sub(1) };
                (s.name, transcoded)
            })
            .collect())
    }

    async fn players(&self) -> Result<Vec<Player>, MediaError> {
        let url = format!("{}/api/v1/clients/?count=10000", self.base_url);
        let list: ClientList = self.client.get(url).send().await?.error_for_status()?.json().await?;
        if list.code != 0 || list.clients.len() < list.total {
            return Err(MediaError::Answer(format!("code {}, {} of {} clients", list.code, list.clients.len(), list.total)));
        }
        let players = list.clients.into_iter().filter(|c| !c.publish);
        Ok(players.map(|c| Player { client_id: c.id, stream: c.name, is_settled: c.alive >= SETTLED_SECONDS }).collect())
    }

    async fn last_segment(&self, room: Uuid) -> Result<Option<Segment>, MediaError> {
        let directory = format!("{}/live/{room}", self.base_url);
        let answer = self.client.get(format!("{directory}/index.m3u8")).send().await?;
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let playlist = answer.error_for_status()?.text().await?;
        let Some((seconds, name)) = last_entry(&playlist) else { return Ok(None) };
        let duration = Duration::try_from_secs_f64(seconds).map_err(|error| MediaError::Answer(error.to_string()))?;
        Ok(Some(Segment { url: format!("{directory}/{name}"), duration }))
    }

    async fn disconnect(&self, client_id: &str) -> Result<(), MediaError> {
        let url = format!("{}/api/v1/clients/{client_id}", self.base_url);
        self.client.delete(url).send().await?.error_for_status()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_segment_of_a_playlist() {
        let head = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-TARGETDURATION:3\n";
        assert_eq!(last_entry(head), None);
        let playlist = format!("{head}#EXT-X-DISCONTINUITY\n#EXTINF:2.021, no desc\n0.ts\n#EXTINF:2.000, no desc\n1.ts\n");
        assert_eq!(last_entry(&playlist), Some((2.0, "1.ts")));
        assert_eq!(last_entry("#EXTINF:x, no desc\n1.ts\n"), None);
    }
}
