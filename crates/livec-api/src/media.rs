//! Boundary to the server that delivers streams to the audience.

use std::{collections::HashMap, time::Duration};

use serde::Deserialize;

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
    pub has_picture: bool,
}

pub trait Delivery: Send + Sync {
    /// Lists streams that have a publisher, by stream name.
    fn live_streams(&self) -> impl Future<Output = Result<HashMap<String, LiveStream>, MediaError>> + Send;
    fn disconnect(&self, client_id: &str) -> impl Future<Output = Result<(), MediaError>> + Send;
}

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
}

impl Srs {
    pub fn new(base_url: String) -> Result<Self, MediaError> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).build()?;
        Ok(Self { base_url, client })
    }
}

impl Delivery for Srs {
    async fn live_streams(&self) -> Result<HashMap<String, LiveStream>, MediaError> {
        let url = format!("{}/api/v1/streams/?count=10000", self.base_url);
        let list: StreamList = self.client.get(url).send().await?.error_for_status()?.json().await?;
        if list.code != 0 || list.streams.len() < list.total {
            return Err(MediaError::Answer(format!("code {}, {} of {} streams", list.code, list.streams.len(), list.total)));
        }
        Ok(list
            .streams
            .into_iter()
            .filter(|s| s.publish.active)
            .filter_map(|s| {
                let has_picture = s.video.is_some_and(|v| v.width > 0);
                Some((s.name, LiveStream { client_id: s.publish.cid?, has_picture }))
            })
            .collect())
    }

    async fn disconnect(&self, client_id: &str) -> Result<(), MediaError> {
        let url = format!("{}/api/v1/clients/{client_id}", self.base_url);
        self.client.delete(url).send().await?.error_for_status()?;
        Ok(())
    }
}
