use crate::client::{ApiTransport, BiliResponse, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone)]
pub struct DynamicClient {
    client: Arc<ApiTransport>,
}

impl DynamicClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Get a user's own dynamic feed.
    ///
    /// `GET https://api.bilibili.com/x/polymer/web-dynamic/v1/feed/space`
    ///
    /// - `host_mid`: target user id
    /// - `offset`: cursor from the previous page; omit for the first page
    pub async fn space_feed(
        &self,
        host_mid: i64,
        offset: Option<&str>,
    ) -> Result<BiliResponse<DynamicFeedResult>, BiliError> {
        let mut params = Params::new()
            .push_val("host_mid", host_mid)
            .push_val("timezone_offset", -480)
            .push("features", "itemOpusStyle");
        if let Some(offset) = offset.filter(|offset| !offset.is_empty()) {
            params = params.push("offset", offset);
        }
        self.client
            .get(
                "https://api.bilibili.com/x/polymer/web-dynamic/v1/feed/space",
                params,
            )
            .await
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct DynamicFeedResult {
    pub items: Vec<serde_json::Value>,
    pub offset: Option<String>,
    pub has_more: bool,
}
