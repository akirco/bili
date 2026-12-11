use crate::client::{ApiTransport, BiliResponse, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone)]
pub struct AudioClient {
    client: Arc<ApiTransport>,
}

impl AudioClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Get the audio playback URL (legacy endpoint)
    ///
    /// `GET https://www.bilibili.com/audio/music-service-c/web/url`
    ///
    /// The Bilibili audio area no longer accepts submissions, but legacy audio can
    /// still be fetched through this endpoint; paid audio only returns a preview
    /// clip. The endpoint still works, so it is not marked as deprecated.
    ///
    /// - `sid`: audio sid
    pub async fn stream_url(&self, sid: i64) -> Result<BiliResponse<AudioStreamUrl>, BiliError> {
        let params = Params::new()
            .push_val("sid", sid)
            .push("privilege", "2")
            .push("quality", "2");
        self.client
            .get(
                "https://www.bilibili.com/audio/music-service-c/web/url",
                params,
            )
            .await
    }
}

/// Audio stream URL (`data` of `audio/music-service-c/web/url`).
///
/// The endpoint returns the quality field as `type`, the validity period as
/// `timeout` (seconds), and the audio URLs in the `cdns` array (the first is
/// usually the primary address, the rest are backups).
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct AudioStreamUrl {
    pub sid: i64,
    /// Quality ID: -1 preview / 1 192K / 2 320K / 3 FLAC
    #[serde(rename = "type")]
    pub quality: i64,
    pub info: String,
    /// How long the URL is valid, in seconds (usually 3 hours)
    pub timeout: i64,
    pub size: i64,
    pub cdns: Vec<String>,
    pub qualities: Option<Vec<AudioQuality>>,
    pub title: String,
    pub cover: String,
}

/// A quality entry in `AudioStreamUrl::qualities`.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct AudioQuality {
    #[serde(rename = "type")]
    pub quality: i64,
    pub desc: String,
    pub size: i64,
    pub bps: String,
    pub tag: String,
    /// 0: no membership required / 1: membership required
    pub require: i64,
    pub requiredesc: String,
}
