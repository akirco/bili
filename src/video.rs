use crate::client::{ApiTransport, BiliResponse, Params};
use crate::device;
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub use crate::client::Mid;
pub use crate::subtitle::{
    VideoSubtitle, VideoSubtitleAuthor, VideoSubtitleItem, VideoSubtitleList,
};

/// Everything `VideoClient::playurl` needs.
///
/// A request struct keeps the six optional/required knobs readable; positional
/// `playurl(aid, bvid, cid, qn, fnval, fourk)` was easy to call wrong.
///
/// ```
/// use bili::video::{PlayurlRequest, VideoRef};
///
/// let request = PlayurlRequest::new(VideoRef::Bvid("BV1xx411c7mD"), 12345);
/// assert_eq!(request.cid, 12345);
/// assert_eq!(request.qn, None);
/// ```
#[derive(Clone, Debug)]
pub struct PlayurlRequest<'a> {
    /// Video to fetch (`aid` or `bvid`).
    pub video: VideoRef<'a>,
    /// Part cid.
    pub cid: i64,
    /// Quality (`qn`); the API default is 80 (1080P).
    pub qn: Option<i64>,
    /// Stream format bitmask (`fnval`); the API default is 16 (DASH).
    pub fnval: Option<i64>,
    /// Whether 4K is allowed (`fourk`: 0/1).
    pub fourk: Option<i64>,
}

impl<'a> PlayurlRequest<'a> {
    /// Start with just the required fields; all options default to `None`.
    #[must_use]
    pub fn new(video: VideoRef<'a>, cid: i64) -> Self {
        Self {
            video,
            cid,
            qn: None,
            fnval: None,
            fourk: None,
        }
    }
}

/// Append `aid` / `bvid` to a parameter list.
fn push_video_ref(params: Params, video: VideoRef<'_>) -> Params {
    match video {
        VideoRef::Aid(aid) => params.push_val("aid", aid),
        VideoRef::Bvid(bvid) => params.push("bvid", bvid),
    }
}

#[derive(Clone)]
pub struct VideoClient {
    client: Arc<ApiTransport>,
}

impl VideoClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Get detailed video info (web).
    ///
    /// `GET https://api.bilibili.com/x/web-interface/view`
    ///
    /// - `video`: submission `aid` or `bvid`
    pub async fn info(&self, video: VideoRef<'_>) -> Result<BiliResponse<VideoInfo>, BiliError> {
        let params = push_video_ref(Params::new(), video);
        self.client
            .get("https://api.bilibili.com/x/web-interface/view", params)
            .await
    }

    /// Get video stream URLs (web, Wbi-signed).
    ///
    /// `GET https://api.bilibili.com/x/player/wbi/playurl`
    ///
    /// `request` holds the submission reference, cid, quality, and all other
    /// parameters, avoiding mistakes from a long positional argument list.
    pub async fn playurl(
        &self,
        request: PlayurlRequest<'_>,
    ) -> Result<BiliResponse<VideoUrlResult>, BiliError> {
        let mut params = match request.video {
            VideoRef::Aid(aid) => Params::new().push_val("avid", aid),
            VideoRef::Bvid(bvid) => Params::new().push("bvid", bvid),
        };
        params = params.push_val("cid", request.cid);
        params = params.push_val("qn", request.qn.unwrap_or(80));
        params = params.push_val("fnval", request.fnval.unwrap_or(16));
        params = params.push("fnver", "0");
        if let Some(f) = request.fourk {
            params = params.push_val("fourk", f);
        }

        self.client
            .wbi_get("https://api.bilibili.com/x/player/wbi/playurl", params)
            .await
    }

    /// Get the current popular video list.
    ///
    /// `GET https://api.bilibili.com/x/web-interface/popular`
    ///
    /// - `pn`: page number (default 1)
    /// - `ps`: items per page (default 20)
    pub async fn popular(
        &self,
        pn: Option<i64>,
        ps: Option<i64>,
    ) -> Result<BiliResponse<VideoHotResult>, BiliError> {
        let params = Params::new()
            .push_val("ps", ps.unwrap_or(20))
            .push_val("pn", pn.unwrap_or(1))
            .push("web_location", "333.934");
        self.client
            .wbi_get("https://api.bilibili.com/x/web-interface/popular", params)
            .await
    }

    /// Get related videos.
    ///
    /// `GET https://api.bilibili.com/x/web-interface/archive/related`
    ///
    /// - `video`: submission `aid` or `bvid`
    pub async fn related(
        &self,
        video: VideoRef<'_>,
    ) -> Result<BiliResponse<VideoRecommendResult>, BiliError> {
        let params = push_video_ref(Params::new(), video);
        self.client
            .get(
                "https://api.bilibili.com/x/web-interface/archive/related",
                params,
            )
            .await
    }

    /// Get recommended videos from the homepage.
    ///
    /// `GET https://api.bilibili.com/x/web-interface/index/top/feed/rcmd`
    ///
    /// - `fresh_type`: refresh type (default 3)
    /// - `ps`: count (default 20)
    pub async fn rcmd(&self, ps: Option<i64>) -> Result<BiliResponse<VideoRcmdResult>, BiliError> {
        let params = Params::new()
            .push("web_location", "1430650")
            .push("y_num", "4")
            .push("fresh_type", "4")
            .push("feed_version", "V8")
            .push("fresh_idx_1h", "1")
            .push("fetch_row", "4")
            .push("fresh_idx", "1")
            .push("brush", "1")
            .push("device", "win")
            .push("homepage_ver", "1")
            .push_val("ps", ps.unwrap_or(20))
            .push("last_y_num", "5")
            .push("screen", device::browser_resolution())
            .push("seo_info", "")
            .push("tt_exp", "")
            .push("last_showlist", "")
            .push_val(
                "uniq_id",
                rand::random_range(1_000_000_000_000_i64..10_000_000_000_000_i64),
            );
        self.client
            .wbi_get(
                "https://api.bilibili.com/x/web-interface/index/top/feed/rcmd",
                params,
            )
            .await
    }

    /// Get the video ranking list for a category.
    ///
    /// `GET https://api.bilibili.com/x/web-interface/ranking/v2`
    ///
    /// This endpoint returns 100 items at once and does **not** support `pn` /
    /// `ps`, so the client paginates locally to keep the CLI's `--pn` / `--ps`
    /// semantics.
    ///
    /// - `pn`: page number (default 1)
    /// - `ps`: items per page (default 20)
    /// - `rid`: target region tid (default 0 = all sites, main regions only)
    pub async fn hot(
        &self,
        pn: Option<i64>,
        ps: Option<i64>,
        rid: Option<&str>,
    ) -> Result<BiliResponse<VideoHotResult>, BiliError> {
        let params = Params::new().push("rid", rid.unwrap_or("0"));
        let resp = self
            .client
            .get::<VideoHotResult>(
                "https://api.bilibili.com/x/web-interface/ranking/v2",
                params,
            )
            .await?;
        Ok(paginate_hot(resp, pn.unwrap_or(1), ps.unwrap_or(20)))
    }

    /// Resolve a video's identifiers (`aid`, first-part `cid`, `pages`) from a `bvid`.
    ///
    /// This is the convenience entry point used by the CLI: every command that
    /// needs an `aid` or a `cid` can start from a `bvid`.
    ///
    /// # Errors
    ///
    /// Propagates request errors, or returns [`BiliError::NullData`] when the
    /// endpoint returns no data.
    pub async fn resolve_ids(&self, bvid: &str) -> Result<VideoIds, BiliError> {
        let mut params = Params::new().push("bvid", bvid);
        self.fetch_ids(&mut params).await
    }

    /// Resolve a video's `(aid, cid)` from a `bvid`.
    ///
    /// `cid` is the first part's cid; use [`Self::resolve_ids`] to reach other
    /// parts of a multi-part video.
    ///
    /// # Errors
    ///
    /// Propagates request errors, or returns [`BiliError::NullData`] when the
    /// endpoint returns no data.
    pub async fn resolve_ids_from_bvid(&self, bvid: &str) -> Result<(i64, i64), BiliError> {
        let ids = self.resolve_ids(bvid).await?;
        Ok((ids.aid, ids.cid))
    }

    /// Old name for [`Self::resolve_ids_from_bvid`]; the name said "bvid" but
    /// returned two ids, which was easy to misread.
    ///
    /// # Errors
    ///
    /// Same as [`Self::resolve_ids_from_bvid`].
    #[deprecated(note = "use VideoClient::resolve_ids_from_bvid()")]
    pub async fn resolve_bvid(&self, bvid: &str) -> Result<(i64, i64), BiliError> {
        self.resolve_ids_from_bvid(bvid).await
    }

    /// Resolve `(aid, cid)` for a specific part, defaulting to the first part.
    ///
    /// # Errors
    ///
    /// Propagates request errors, or returns [`BiliError::NoSuchPage`] when
    /// `page` is not part of the video.
    pub async fn resolve_for_page(
        &self,
        bvid: &str,
        page: Option<i64>,
    ) -> Result<(i64, i64), BiliError> {
        let ids = self.resolve_ids(bvid).await?;
        let cid = match page {
            Some(p) => ids.cid_of_page(p).ok_or(BiliError::NoSuchPage(p))?,
            None => ids.cid,
        };
        Ok((ids.aid, cid))
    }

    /// Resolve a video's `cid` from either an `aid` or a `bvid`.
    ///
    /// # Errors
    ///
    /// Propagates request errors, or returns [`BiliError::NullData`] when the
    /// endpoint returns no data.
    pub async fn resolve_cid(
        &self,
        aid: Option<i64>,
        bvid: Option<&str>,
    ) -> Result<i64, BiliError> {
        let mut params = Params::new();
        if let Some(aid) = aid {
            params = params.push_val("aid", aid);
        }
        if let Some(bvid) = bvid {
            params = params.push("bvid", bvid);
        }
        Ok(self.fetch_ids(&mut params).await?.cid)
    }

    async fn fetch_ids(&self, params: &mut Params) -> Result<VideoIds, BiliError> {
        let endpoint = format!(
            "view?{}",
            params
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("&")
        );
        let resp = self
            .client
            .get::<VideoInfo>(
                "https://api.bilibili.com/x/web-interface/view",
                std::mem::take(params),
            )
            .await?;
        let info = resp.data.ok_or(BiliError::NullData { endpoint })?;
        Ok(VideoIds {
            aid: info.aid,
            cid: info.cid,
            pages: info.pages,
        })
    }
}

/// Slice the 100-item ranking response according to `pn` / `ps`.
fn paginate_hot(
    mut resp: BiliResponse<VideoHotResult>,
    pn: i64,
    ps: i64,
) -> BiliResponse<VideoHotResult> {
    let pn = pn.max(1);
    let ps = ps.max(1);
    if let Some(data) = &mut resp.data {
        let start = usize::try_from(pn.saturating_sub(1).saturating_mul(ps)).unwrap_or(usize::MAX);
        let page_size = usize::try_from(ps).unwrap_or(usize::MAX);
        data.list = std::mem::take(&mut data.list)
            .into_iter()
            .skip(start)
            .take(page_size)
            .collect();
    }
    resp
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoDescV2 {
    pub raw_text: String,
    pub r#type: i64,
    pub biz_id: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoArgueInfo {
    pub argue_link: String,
    pub argue_msg: String,
    pub argue_type: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoVipLabel {
    pub path: String,
    pub text: String,
    pub label_theme: String,
    pub text_color: String,
    pub bg_style: i64,
    pub bg_color: String,
    pub border_color: String,
    pub use_img_label: bool,
    pub img_label_uri_hans: String,
    pub img_label_uri_hant: String,
    pub img_label_uri_hans_static: String,
    pub img_label_uri_hant_static: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoVip {
    pub r#type: i64,
    pub status: i64,
    pub due_date: i64,
    pub vip_pay_type: i64,
    pub theme_type: i64,
    pub label: VideoVipLabel,
    pub avatar_subscript: i64,
    pub nickname_color: String,
    pub role: i64,
    pub avatar_subscript_url: String,
    pub tv_vip_status: i64,
    pub tv_vip_pay_type: i64,
    pub tv_due_date: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoOfficial {
    pub role: i64,
    pub title: String,
    pub desc: String,
    pub r#type: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoStaff {
    pub mid: Mid,
    pub title: String,
    pub name: String,
    pub face: String,
    pub vip: VideoVip,
    pub official: VideoOfficial,
    pub follower: i64,
    pub label_style: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoHonor {
    pub aid: i64,
    pub r#type: i64,
    pub desc: String,
    pub weekly_recommend_num: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoHonorReply {
    pub honor: Vec<VideoHonor>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoUserGarb {
    pub url_image_ani_cut: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)] // mirrors the upstream API shape
pub struct VideoInfo {
    pub bvid: String,
    pub aid: i64,
    pub videos: i64,
    pub tid: i64,
    pub tid_v2: i64,
    pub tname: String,
    pub tname_v2: String,
    pub copyright: i64,
    pub pic: String,
    pub title: String,
    pub pubdate: i64,
    pub ctime: i64,
    pub desc: String,
    pub desc_v2: Option<Vec<VideoDescV2>>,
    pub state: i64,
    pub duration: i64,
    pub forward: Option<i64>,
    pub mission_id: Option<i64>,
    pub redirect_url: Option<String>,
    pub rights: VideoRights,
    pub owner: VideoOwner,
    pub stat: VideoStat,
    pub argue_info: VideoArgueInfo,
    pub dynamic: String,
    pub cid: i64,
    pub dimension: VideoDimension,
    pub premiere: Option<serde_json::Value>,
    pub teenage_mode: i64,
    pub is_chargeable_season: bool,
    pub is_story: bool,
    pub is_upower_exclusive: bool,
    pub is_upower_play: bool,
    pub is_upower_preview: bool,
    pub no_cache: bool,
    pub pages: Vec<VideoPage>,
    pub subtitle: VideoSubtitle,
    pub staff: Option<Vec<VideoStaff>>,
    pub is_season_display: bool,
    pub user_garb: VideoUserGarb,
    pub honor_reply: VideoHonorReply,
    pub like_icon: String,
    pub need_jump_bv: bool,
    pub disable_show_up_info: bool,
    pub is_story_play: i64,
    pub is_view_self: bool,
    pub enable_vt: Option<i64>,
    pub vt_display: Option<String>,
    pub is_upower_exclusive_with_qa: Option<bool>,
}

/// Video reference, returned by [`crate::video::VideoClient::resolve_ids`].
///
/// `cid` is the cid of the first part; for multi-part videos use
/// [`VideoIds::cid_of_page`] to reach the others.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoIds {
    /// Submission avid
    pub aid: i64,
    /// cid of the first part
    pub cid: i64,
    /// All parts
    pub pages: Vec<VideoPage>,
}

impl VideoIds {
    /// Get the cid of the given part (1-based).
    #[must_use]
    pub fn cid_of_page(&self, page: i64) -> Option<i64> {
        self.pages.iter().find(|p| p.page == page).map(|p| p.cid)
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoHotResult {
    pub list: Vec<VideoHotItem>,
    pub note: Option<String>,
}

/// Popular video item
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoHotItem {
    pub aid: i64,
    pub bvid: String,
    pub title: String,
    pub pic: String,
    pub desc: String,
    pub duration: i64,
    pub owner: VideoOwner,
    pub stat: VideoStat,
    pub pubdate: i64,
    pub tname: String,
    pub r#type: i64,
    pub goto: String,
    pub uri: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoRankPage {
    pub num: i64,
    pub size: i64,
    pub count: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoRecommendItem {
    pub aid: i64,
    pub bvid: String,
    pub cid: i64,
    pub title: String,
    pub pic: String,
    pub desc: String,
    /// Actual duration in seconds (number); old docs showed a string.
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub duration: i64,
    pub pubdate: i64,
    pub tname: String,
    pub owner: Option<VideoOwner>,
    pub stat: Option<VideoStat>,
    pub r#type: Option<i64>,
    // 以下字段在旧文档/部分响应中存在，保留兼容。
    pub url: Option<String>,
    pub author: Option<String>,
    pub mid: Option<Mid>,
    pub play: Option<i64>,
    pub danmaku: Option<i64>,
    pub is_live_playback: Option<bool>,
    pub is_follow: Option<bool>,
    pub is_upower_exclusive: Option<bool>,
    pub cnt_info: Option<VideoStat>,
}

/// The `data` of `x/web-interface/archive/related` is directly the array of
/// recommended videos.
pub type VideoRecommendResult = Vec<VideoRecommendItem>;

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoUrlResult {
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub v_voucher: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub from: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub result: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub message: String,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub quality: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub format: String,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub timelength: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub accept_format: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub accept_description: Vec<String>,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub accept_quality: Vec<i64>,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub video_codecid: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub seek_param: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub seek_type: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub durl: Vec<VideoUrlItem>,
    #[serde(default)]
    pub dash: Option<DashStream>,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub support_formats: Vec<SupportFormat>,
    #[serde(default)]
    pub high_format: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub last_play_time: i64,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub last_play_cid: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub cur_language: String,
}

/// Supported play formats
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct SupportFormat {
    pub quality: i64,
    pub format: String,
    pub new_description: String,
    pub display_desc: String,
    pub superscript: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub codecs: Vec<String>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct DashStream {
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub duration: i64,
    #[serde(default)]
    pub min_buffer_time: f64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub video: Vec<DashVideoItem>,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub audio: Vec<DashAudioItem>,
    #[serde(default)]
    pub dolby: Option<DashDolby>,
    #[serde(default)]
    pub flac: Option<DashFlac>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct DashVideoItem {
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub id: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub base_url: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub backup_url: Vec<String>,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub bandwidth: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub mime_type: String,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub codecs: String,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub width: i64,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub height: i64,
    #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
    pub frame_rate: String,
    #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
    pub codecid: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct DashAudioItem {
    pub id: i64,
    pub base_url: String,
    #[serde(default)]
    pub backup_url: Vec<String>,
    pub bandwidth: i64,
    pub mime_type: String,
    pub codecs: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct DashDolby {
    #[serde(default)]
    pub audio: Option<Vec<DashAudioItem>>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct DashFlac {
    pub audio: Option<DashAudioItem>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoUrlItem {
    pub order: i64,
    pub length: i64,
    pub size: i64,
    pub ahead: String,
    pub vhead: String,
    pub url: String,
    pub backup_url: Vec<String>,
}

/// Homepage recommended video list
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoRcmdResult {
    pub item: Vec<VideoRcmdItem>,
}

/// Homepage recommended video item
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoRcmdItem {
    pub id: i64,
    pub bvid: String,
    pub title: String,
    pub pic: String,
    pub desc: String,
    pub duration: i64,
    pub owner: Option<VideoOwner>,
    pub stat: Option<VideoStat>,
    pub goto: String,
    pub uri: String,
    pub r#type: i64,
    pub jump: Option<VideoRcmdJump>,
}

/// Recommended video jump info
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoRcmdJump {
    pub goto: String,
    pub uri: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoRights {
    pub bp: i64,
    pub elec: i64,
    pub download: i64,
    pub movie: i64,
    pub pay: i64,
    pub hd5: i64,
    pub no_reprint: i64,
    pub autoplay: i64,
    pub ugc_pay: i64,
    pub is_cooperation: i64,
    pub ugc_pay_preview: i64,
    pub no_background: i64,
    pub clean_mode: i64,
    pub is_stein_gate: i64,
    pub is_360: i64,
    pub no_share: i64,
    pub arc_pay: i64,
    pub free_watch: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoOwner {
    pub mid: Mid,
    pub name: String,
    pub face: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoStat {
    pub aid: i64,
    pub view: i64,
    pub danmaku: i64,
    pub reply: i64,
    pub favorite: i64,
    pub coin: i64,
    pub share: i64,
    pub now_rank: i64,
    pub his_rank: i64,
    pub like: i64,
    #[serde(default)]
    pub dislike: i64,
    pub evaluation: String,
    pub vt: i64,
    #[serde(default)]
    pub vv: i64,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoDimension {
    pub width: i64,
    pub height: i64,
    pub rotate: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VideoPage {
    pub cid: i64,
    pub page: i64,
    pub from: String,
    pub part: String,
    pub duration: i64,
    pub vid: String,
    pub weblink: String,
    pub dimension: Option<VideoDimension>,
    pub ctime: Option<i64>,
}

/// Reference to a video by either `aid` or `bvid`.
///
/// Using an enum instead of `(Option<i64>, Option<&str>)` makes the
/// "exactly one of aid/bvid" rule compile-time checked.
///
/// ```
/// use bili::video::VideoRef;
///
/// let by_bvid = VideoRef::Bvid("BV1xx411c7mD");
/// let by_aid = VideoRef::Aid(170_001);
/// assert!(matches!(by_bvid, VideoRef::Bvid(_)));
/// assert!(matches!(by_aid, VideoRef::Aid(_)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoRef<'a> {
    /// Numeric `aid` (`avid`).
    Aid(i64),
    /// `BV` id.
    Bvid(&'a str),
}

impl<'a> VideoRef<'a> {
    /// The numeric id, if this reference is an `aid`.
    #[must_use]
    pub fn aid(self) -> Option<i64> {
        match self {
            Self::Aid(aid) => Some(aid),
            Self::Bvid(_) => None,
        }
    }

    /// The `BV` id, if this reference is a `bvid`.
    #[must_use]
    pub fn bvid(self) -> Option<&'a str> {
        match self {
            Self::Aid(_) => None,
            Self::Bvid(bvid) => Some(bvid),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hot_response(count: i64) -> BiliResponse<VideoHotResult> {
        BiliResponse {
            code: 0,
            message: String::new(),
            ttl: Some(1),
            data: Some(VideoHotResult {
                list: (0..count)
                    .map(|aid| VideoHotItem {
                        aid,
                        ..VideoHotItem::default()
                    })
                    .collect(),
                note: None,
            }),
        }
    }

    fn aids(resp: &BiliResponse<VideoHotResult>) -> Vec<i64> {
        resp.data
            .as_ref()
            .map(|d| d.list.iter().map(|v| v.aid).collect())
            .unwrap_or_default()
    }

    #[test]
    fn hot_paginates_locally() {
        let page = paginate_hot(hot_response(45), 2, 20);
        assert_eq!(aids(&page), (20..40).collect::<Vec<_>>());

        let last = paginate_hot(hot_response(45), 3, 20);
        assert_eq!(aids(&last), (40..45).collect::<Vec<_>>());

        let beyond = paginate_hot(hot_response(45), 4, 20);
        assert_eq!(aids(&beyond), Vec::<i64>::new());
    }

    #[test]
    fn hot_rejects_non_positive_page_params() {
        let page = paginate_hot(hot_response(5), 0, 0);
        assert_eq!(aids(&page), vec![0]);
    }

    #[test]
    fn video_ids_cid_of_page() {
        let ids = VideoIds {
            aid: 1,
            cid: 10,
            pages: vec![
                VideoPage {
                    cid: 10,
                    page: 1,
                    ..Default::default()
                },
                VideoPage {
                    cid: 20,
                    page: 2,
                    ..Default::default()
                },
            ],
        };
        assert_eq!(ids.cid_of_page(1), Some(10));
        assert_eq!(ids.cid_of_page(2), Some(20));
        assert_eq!(ids.cid_of_page(3), None);
    }
}
