use crate::client::Mid;
use crate::client::{ApiTransport, BiliResponse, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone)]
pub struct SubtitleClient {
    client: Arc<ApiTransport>,
}

/// `data` of the player endpoint only carries `subtitle` among the fields we need.
#[derive(serde::Deserialize)]
struct PlayerSubtitleData {
    #[serde(default)]
    subtitle: VideoSubtitle,
}

impl SubtitleClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Get the video subtitle list
    ///
    /// `GET https://api.bilibili.com/x/player/wbi/v2` (Wbi-signed)
    ///
    /// Returns `data.subtitle`; the subtitle list is empty when not logged in
    /// or when there are no subtitles.
    ///
    /// - `aid`: submission avid (either aid or bvid)
    /// - `bvid`: submission bvid (either aid or bvid)
    /// - `cid`: video cid
    pub async fn list(
        &self,
        aid: Option<i64>,
        bvid: Option<&str>,
        cid: i64,
    ) -> Result<BiliResponse<VideoSubtitle>, BiliError> {
        let params = video_params(aid, bvid, cid)
            .push("isGaiaAvoided", "false")
            .push("web_location", "1315873");
        let resp = self
            .client
            .wbi_get_dm::<PlayerSubtitleData>("https://api.bilibili.com/x/player/wbi/v2", params)
            .await?;
        Ok(BiliResponse {
            code: resp.code,
            message: resp.message,
            ttl: resp.ttl,
            data: resp.data.map(|d| d.subtitle),
        })
    }

    /// Get the video AI summary (abstract + outline + AI subtitles)
    ///
    /// `GET https://api.bilibili.com/x/web-interface/view/conclusion/get` (Wbi-signed)
    ///
    /// - `aid`: submission avid (either aid or bvid)
    /// - `bvid`: submission bvid (either aid or bvid)
    /// - `cid`: video cid
    /// - `up_mid`: uploader mid (optional)
    pub async fn summary(
        &self,
        aid: Option<i64>,
        bvid: Option<&str>,
        cid: i64,
        up_mid: Option<i64>,
    ) -> Result<BiliResponse<SubtitleConclusionResult>, BiliError> {
        let params = video_params(aid, bvid, cid).push_opt_val("up_mid", up_mid);
        self.client
            .wbi_get(
                "https://api.bilibili.com/x/web-interface/view/conclusion/get",
                params,
            )
            .await
    }
}

fn video_params(aid: Option<i64>, bvid: Option<&str>, cid: i64) -> Params {
    Params::new()
        .push_opt_val("aid", aid)
        .push_opt("bvid", bvid)
        .push_val("cid", cid)
}

/// Video AI summary result (the `data` of `view/conclusion/get`).
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SubtitleConclusionResult {
    /// Summary status: -1 unsupported / 0 has abstract / 1 no abstract
    pub code: i64,
    pub model_result: SubtitleModelResult,
    /// Summary id
    pub stid: String,
    pub status: i64,
    pub like_num: i64,
    pub dislike_num: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SubtitleModelResult {
    /// 0 no abstract / 1 summary only / 2 summary and outline
    pub result_type: i64,
    /// Video abstract
    pub summary: String,
    /// Sectioned outline
    pub outline: Vec<SubtitleOutline>,
    /// AI subtitles (usually length 1 when there is a result)
    pub subtitle: Vec<SubtitleSection>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SubtitleOutline {
    pub title: String,
    pub part_outline: Vec<SubtitlePartOutline>,
    /// Section start time (seconds)
    pub timestamp: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SubtitlePartOutline {
    /// Point start time (seconds)
    pub timestamp: i64,
    pub content: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SubtitleSection {
    pub part_subtitle: Vec<SubtitlePartSubtitle>,
    /// Subtitle recognition start time (seconds)
    pub timestamp: i64,
    pub title: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SubtitlePartSubtitle {
    pub content: String,
    pub start_timestamp: i64,
    pub end_timestamp: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoSubtitleAuthor {
    pub mid: Mid,
    pub name: String,
    pub sex: String,
    pub face: String,
    pub sign: String,
    pub rank: i64,
    pub birthday: i64,
    pub is_fake_account: i64,
    pub is_deleted: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoSubtitleItem {
    pub id: i64,
    pub lan: String,
    pub lan_doc: String,
    pub is_lock: bool,
    #[serde(default)]
    pub author_mid: Option<Mid>,
    pub subtitle_url: String,
    pub author: VideoSubtitleAuthor,
    pub r#type: Option<i64>,
    pub id_str: Option<String>,
    pub ai_type: Option<i64>,
    pub ai_status: Option<i64>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoSubtitle {
    pub allow_submit: bool,
    /// Default language info
    pub lan: String,
    pub lan_doc: String,
    /// Subtitle list (the endpoint field name is `subtitles`)
    #[serde(rename = "subtitles")]
    pub list: Vec<VideoSubtitleItem>,
}

/// Old name for [`VideoSubtitleItem`]; kept so existing callers keep compiling.
pub type VideoSubtitleList = VideoSubtitleItem;
