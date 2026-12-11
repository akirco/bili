use crate::client::{ApiTransport, BiliResponse, FormBuilder, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Tracking fields the web player submits with like/coin/triple.
const VIDEO_SPMID: &str = "333.788.0.0";
const STATISTICS: &str = r#"{"appId":100,"platform":5}"#;

fn player_fields(form: FormBuilder) -> FormBuilder {
    form.push("eab_x", "1")
        .push("ramval", "0")
        .push("source", "web_normal")
        .push("ga", "1")
}

#[derive(Clone)]
pub struct ActionClient {
    client: Arc<ApiTransport>,
}

impl ActionClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Give coins to a video
    ///
    /// `POST https://api.bilibili.com/x/web-interface/coin/add`
    ///
    /// - `aid`: submission avid
    /// - `multiply`: number of coins (1 or 2, default 1)
    /// - `select_like`: whether to also like while giving coins (defaults to no like)
    pub async fn coin_video(
        &self,
        aid: i64,
        multiply: Option<i64>,
        select_like: Option<bool>,
    ) -> Result<BiliResponse<CoinResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("aid", aid)
            .push_val("multiply", multiply.unwrap_or(1))
            .push(
                "select_like",
                if select_like.unwrap_or(false) {
                    "1"
                } else {
                    "0"
                },
            )
            .push("cross_domain", "true")
            .push("from_spmid", "")
            .push("spmid", VIDEO_SPMID)
            .push("statistics", STATISTICS);
        let form = player_fields(form).csrf(csrf).build();

        self.client
            .post("https://api.bilibili.com/x/web-interface/coin/add", &form)
            .await
    }

    /// Check whether coins have already been given to a video
    ///
    /// `GET https://api.bilibili.com/x/web-interface/archive/coins`
    ///
    /// - `aid`: submission avid
    pub async fn has_coin(&self, aid: i64) -> Result<BiliResponse<HasCoinResult>, BiliError> {
        let params = Params::new().push_val("aid", aid);
        self.client
            .get(
                "https://api.bilibili.com/x/web-interface/archive/coins",
                params,
            )
            .await
    }

    /// Like/unlike a video
    ///
    /// `POST https://api.bilibili.com/x/web-interface/archive/like`
    ///
    /// - `aid`: submission avid
    /// - `like`: true=like, false=unlike
    pub async fn like_video(
        &self,
        aid: i64,
        like: bool,
    ) -> Result<BiliResponse<serde_json::Value>, BiliError> {
        let csrf = self.client.csrf()?;
        let like_val = if like { "1" } else { "2" };

        let form = FormBuilder::new()
            .push_val("aid", aid)
            .push("like", like_val)
            .push("from_spmid", "")
            .push("spmid", VIDEO_SPMID)
            .push("statistics", STATISTICS);
        let form = player_fields(form).csrf(csrf).build();

        self.client
            .post(
                "https://api.bilibili.com/x/web-interface/archive/like",
                &form,
            )
            .await
    }

    /// Check whether a video has already been liked
    ///
    /// `GET https://api.bilibili.com/x/web-interface/archive/has/like`
    ///
    /// - `aid`: submission avid
    pub async fn has_like(&self, aid: i64) -> Result<BiliResponse<HasLikeResult>, BiliError> {
        let params = Params::new().push_val("aid", aid);
        self.client
            .get(
                "https://api.bilibili.com/x/web-interface/archive/has/like",
                params,
            )
            .await
    }

    /// One-click triple action (like + coin + favorite)
    ///
    /// `POST https://api.bilibili.com/x/web-interface/archive/like/triple`
    ///
    /// - `aid`: submission avid
    pub async fn triple(&self, aid: i64) -> Result<BiliResponse<TripleResult>, BiliError> {
        let csrf = self.client.csrf()?;

        let form = FormBuilder::new()
            .push_val("aid", aid)
            .push("from_spmid", "")
            .push("spmid", VIDEO_SPMID)
            .push("statistics", STATISTICS);
        let form = player_fields(form).csrf(csrf).build();

        self.client
            .post(
                "https://api.bilibili.com/x/web-interface/archive/like/triple",
                &form,
            )
            .await
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct CoinResult {
    pub like: bool,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HasCoinResult {
    pub multiply: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct HasLikeResult {
    pub like: bool,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct TripleResult {
    pub like: bool,
    pub coin: bool,
    pub fav: bool,
    pub multiply: i64,
}
