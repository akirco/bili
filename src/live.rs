//! Live-related endpoints: live room search, live stream URLs, and live category
//! data.
//!
//! Only three capabilities are covered, all from the web endpoints
//! (`live.bilibili.com` / `api.live.bilibili.com`):
//!
//! - [`LiveClient::search`] — search live rooms by keyword
//! - [`LiveClient::media`] — fetch the playback streams (FLV / HLS) for a live room
//! - [`LiveClient::categories`] — live category list (parent + child categories)

use crate::client::{ApiTransport, BiliResponse, Params};
use crate::error::BiliError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

const LIVE_API: &str = "https://api.live.bilibili.com";
const LIVE_WEB: &str = "https://live.bilibili.com";

/// `access_id` is a gaia token that is valid for roughly a day.
const WEBID_TTL: Duration = Duration::from_hours(24);

/// Per-area `w_webid` cache shared by every [`LiveClient`] built from the same
/// [`BiliClient`], so paging through a category does not re-scrape the page.
#[derive(Default)]
pub(crate) struct WebidCache {
    entries: RwLock<HashMap<(i64, i64), (String, Instant)>>,
}

impl WebidCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    async fn get(&self, key: (i64, i64)) -> Option<String> {
        let guard = self.entries.read().await;
        let (value, expires) = guard.get(&key)?;
        (Instant::now() < *expires).then(|| value.clone())
    }

    async fn insert(&self, key: (i64, i64), value: String) {
        self.entries
            .write()
            .await
            .insert(key, (value, Instant::now() + WEBID_TTL));
    }
}

#[derive(Clone)]
pub struct LiveClient {
    client: Arc<ApiTransport>,
}

impl LiveClient {
    pub(crate) fn new(inner: Arc<ApiTransport>) -> Self {
        Self { client: inner }
    }

    /// Search live rooms (Wbi signed)
    ///
    /// `GET https://api.bilibili.com/x/web-interface/wbi/search/type`
    /// (`search_type=live_room`)
    ///
    /// This uses the general search's category endpoint rather than
    /// `live.bilibili.com`'s `searchType`: the result fields are basically the same,
    /// but the former is already a signed public entry point in this crate and does
    /// not need extra anti-crawl parameters such as `qv_id`.
    ///
    /// - `keyword`: keyword to search for
    /// - `page`: page number
    /// - `page_size`: items per page (default 20)
    pub async fn search(
        &self,
        keyword: &str,
        page: Option<i64>,
        page_size: Option<i64>,
    ) -> Result<BiliResponse<LiveSearchResult>, BiliError> {
        let mut params = Params::new()
            .push("search_type", "live_room")
            .push("keyword", keyword)
            // 综合搜索按相关度排序；直播间没有独立的排序开关
            .push("order", "totalrank");
        if let Some(p) = page {
            params = params.push_val("page", p);
        }
        if let Some(ps) = page_size {
            params = params.push_val("page_size", ps);
        }
        self.client
            .wbi_get(
                "https://api.bilibili.com/x/web-interface/wbi/search/type",
                params,
            )
            .await
    }

    /// Fetch the playback streams for a live room (Wbi signed)
    ///
    /// `GET https://api.live.bilibili.com/xlive/web-room/v2/index/getRoomPlayInfo`
    ///
    /// The response is a four-level nested structure of
    /// "protocol → format → codec → URL":
    ///
    /// - `protocol_name`: `http_stream` (HTTP-FLV) or `http_hls` (HLS)
    /// - `format_name`: `flv` / `ts` / `fmp4`
    /// - `codec_name`: `avc` / `hevc`
    ///
    /// Both `ts` and `fmp4` are HLS playlists (`base_url` returns an m3u8); they
    /// differ only in the segment container. Only `flv` is a directly playable FLV.
    ///
    /// [`LivePlayInfo::streams`] flattens the four-level structure into a single
    /// list for convenience.
    ///
    /// - `room_id`: room id (the short id `short_id` also works; Bilibili redirects)
    /// - `qn`: quality; 0 lets the server decide; see `g_qn_desc` for the options
    pub async fn media(
        &self,
        room_id: i64,
        qn: Option<i64>,
    ) -> Result<BiliResponse<LivePlayInfo>, BiliError> {
        let params = Params::new()
            .push_val("room_id", room_id)
            // 0=FLV, 1=HLS，两个都要才拿得到完整列表
            .push("protocol", "0,1")
            .push("format", "0,1,2")
            .push("codec", "0,1,2")
            .push_val("qn", qn.unwrap_or(0))
            .push("platform", "web")
            .push_val("ptype", 8)
            .push_val("dolby", 5)
            .push_val("panorama", 1)
            .push("eotf", "0,1,2")
            .push("supported_drms", "0,1,2,3")
            .push("qrcode", "true")
            .push_val("req_reason", 0)
            // 直播接口的固定埋点值，缺了会 -352
            .push("web_location", "444.8");
        self.client
            .wbi_get(
                &format!("{LIVE_API}/xlive/web-room/v2/index/getRoomPlayInfo"),
                params,
            )
            .await
    }

    /// Live category list
    ///
    /// `GET https://api.live.bilibili.com/xlive/web-interface/v1/index/getWebAreaList`
    ///
    /// `data.data` is an array of parent categories, each with a `list` of child
    /// categories. [`LiveAreaList::flat`] gives a flat one-level list of
    /// "parent + child" entries directly.
    ///
    /// Note that parent category ids are numbers while child category ids are
    /// strings (`"86"`); this is an inconsistency in the API's own serialization, so
    /// the `id` fields differ in type between the two levels.
    pub async fn categories(&self) -> Result<BiliResponse<LiveAreaList>, BiliError> {
        let params = Params::new().push_val("source_id", 2);
        self.client
            .get(
                &format!("{LIVE_API}/xlive/web-interface/v1/index/getWebAreaList"),
                params,
            )
            .await
    }

    /// Fetch the live room list for a category (Wbi signed)
    ///
    /// `GET https://api.live.bilibili.com/xlive/web-interface/v1/second/getList`
    ///
    /// This is the endpoint behind the "live category page". It returns the rooms
    /// **currently live** in a category, sorted by popularity, 40 per page.
    ///
    /// # `w_webid` is required
    ///
    /// Without `w_webid` this endpoint returns `-352` outright. The value is not a
    /// constant; it is a gaia token taken from `window._render_data_.access_id` in
    /// the category page HTML (`live.bilibili.com/p/eden/area-tags`), bound to the
    /// buvid and UA, valid for about a day. So this method first fetches the
    /// category page once for the token, then sends the signed request; it caches
    /// per category within the same [`LiveClient`] so paging does not re-scrape the
    /// HTML on every page.
    ///
    /// # Anonymous availability
    ///
    /// In practice anonymous requests are blocked too (`-352`); login cookies are
    /// needed to reliably get data. Log in first with
    /// [`BiliClient::login`](crate::BiliClient) or `--cookies`.
    ///
    /// # Parameters
    ///
    /// - `parent_area_id`: parent category id (see [`LiveAreaParent::id`])
    /// - `area_id`: child category id; pass `0` for the whole parent category
    /// - `page`: page number, starting from 1
    pub async fn areas(
        &self,
        parent_area_id: i64,
        area_id: i64,
        page: Option<i64>,
    ) -> Result<BiliResponse<LiveRoomList>, BiliError> {
        let page = page.unwrap_or(1);
        let webid = self.area_webid(parent_area_id, area_id).await?;

        let params = Params::new()
            .push("platform", "web")
            .push_val("parent_area_id", parent_area_id)
            .push_val("area_id", area_id)
            // 空串表示按默认（人气）排序；显式传 online 也可以
            .push("sort_type", "")
            .push_val("page", page)
            .push("vajra_business_key", "")
            .push("web_location", "444.253")
            .push("w_webid", webid);
        self.client
            .wbi_get(
                &format!("{LIVE_API}/xlive/web-interface/v1/second/getList"),
                params,
            )
            .await
    }

    /// Fetch the category page's `access_id` (i.e. the `w_webid` for
    /// `second/getList`).
    ///
    /// Errors out when it cannot be fetched and leaves the failure to the caller; do
    /// not write an empty string into the cache, otherwise that category will keep
    /// returning `-352` from then on with no chance to retry.
    async fn area_webid(&self, parent_area_id: i64, area_id: i64) -> Result<String, BiliError> {
        let key = (parent_area_id, area_id);
        if let Some(cached) = self.client.webid_cache.get(key).await {
            return Ok(cached);
        }

        let params = Params::new()
            .push_val("parentAreaId", parent_area_id)
            .push_val("areaId", area_id);
        let html = self
            .client
            .get_text(&format!("{LIVE_WEB}/p/eden/area-tags"), params)
            .await?;
        let webid = extract_access_id(&html)
            .ok_or_else(|| BiliError::Parse("live area-tags did not contain access_id".into()))?;
        self.client.webid_cache.insert(key, webid.clone()).await;
        Ok(webid)
    }
}

/// Extract the token from `"access_id":"<jwt>"`.
///
/// No regex: just find the fixed prefix once, then read up to the next quote.
fn extract_access_id(html: &str) -> Option<String> {
    const NEEDLE: &str = "\"access_id\"";
    let start = html.find(NEEDLE)?;
    let rest = &html[start + NEEDLE.len()..];
    // 跳过 `:` 和空白
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let value = &rest[..end];
    (!value.is_empty()).then(|| value.to_string())
}

/// The `data` of `second/getList`: the rooms currently live in a category.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveRoomList {
    /// Total number of rooms currently live in this category
    pub count: i64,
    /// 1 = there is a next page
    pub has_more: i64,
    pub list: Vec<LiveAreaRoom>,
    pub banner: serde_json::Value,
    pub new_tags: serde_json::Value,
    pub vajra: serde_json::Value,
}

impl LiveRoomList {
    /// Whether there is a next page.
    #[must_use]
    pub fn has_next(&self) -> bool {
        self.has_more == 1 && !self.list.is_empty()
    }
}

/// A live room in a category list.
///
/// Unlike search results, there is **no** `live_status` field here: being in this
/// list already means the room is live.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveAreaRoom {
    pub roomid: i64,
    pub uid: i64,
    pub uname: String,
    /// Avatar
    pub face: String,
    pub title: String,
    /// Cover
    pub cover: String,
    pub system_cover: String,
    pub user_cover: String,
    /// Current popularity
    pub online: i64,
    /// Child category id (numeric)
    pub area_id: i64,
    pub area_name: String,
    pub area_v2_id: i64,
    pub area_v2_name: String,
    pub area_v2_parent_id: i64,
    pub area_v2_parent_name: String,
    pub parent_id: i64,
    /// In practice this field returns `null`, not an absent value or empty string
    #[serde(deserialize_with = "crate::serde_util::null_as_default")]
    pub parent_name: String,
    /// Live/offline related flags; the meaning is defined upstream
    pub flag: i64,
    pub live_key: String,
    pub session_id: String,
    pub is_auto_play: i64,
    /// Number of viewers (for display)
    pub watched_show: serde_json::Value,
    pub verify: serde_json::Value,
}

impl LiveAreaRoom {
    /// Live room URL.
    #[must_use]
    pub fn url(&self) -> String {
        format!("{LIVE_WEB}/{}", self.roomid)
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveSearchResult {
    pub seid: String,
    pub page: i64,
    pub pagesize: i64,
    #[serde(rename = "numResults")]
    pub num_results: i64,
    #[serde(rename = "numPages")]
    pub num_pages: i64,
    pub suggest_keyword: String,
    pub rqt_type: String,
    #[serde(rename = "cost_time")]
    pub cost_time: serde_json::Value,
    pub exp_list: serde_json::Value,
    #[serde(rename = "egg_hit")]
    pub egg_hit: i64,
    pub pageinfo: serde_json::Value,
    /// With `search_type=live_room` this is an array of live rooms.
    ///
    /// Occasionally it degrades to the object form `{"live_room": [...]}`; reading
    /// it via [`Self::rooms`] handles both shapes.
    pub result: serde_json::Value,
    pub show_column: i64,
}

impl LiveSearchResult {
    /// Get the live room list, handling `result` as either an array or
    /// `{live_room: [...]}`.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::Parse`] when `result` is neither an array nor
    /// `{live_room: [...]}`, or when an item fails to parse, so that "the response
    /// shape changed" is not disguised as an empty list.
    pub fn rooms(&self) -> Result<Vec<LiveRoomBrief>, BiliError> {
        let array = if self.result.is_array() {
            self.result.clone()
        } else if self.result.is_null() {
            return Ok(Vec::new());
        } else {
            self.result.get("live_room").cloned().ok_or_else(|| {
                BiliError::Parse("live search result has no live_room array".into())
            })?
        };
        serde_json::from_value(array).map_err(|e| BiliError::Parse(e.to_string()))
    }
}

/// A live room search result item.
///
/// The fields come from real responses; the endpoint occasionally omits some keys,
/// so the whole struct uses `#[serde(default)]`.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveRoomBrief {
    /// Result type, always `live_room`
    #[serde(rename = "type")]
    pub kind: String,
    /// Live room id, equivalent to `roomid`
    pub id: i64,
    pub roomid: i64,
    pub short_id: i64,
    /// Streamer uid
    pub uid: i64,
    pub uname: String,
    pub uface: String,
    pub title: String,
    /// Protocol-relative URL like `//i0.hdslb.com/...`; prepend `https:` to use it
    pub cover: String,
    pub user_cover: String,
    /// Child category id (the numeric form of [`LiveAreaChild::id`])
    pub area: i64,
    /// Child category name, e.g. "Other Single-player".
    ///
    /// When a keyword matches, Bilibili wraps the matched segment in
    /// `<em class="keyword">…</em>`; use [`Self::cate_name_text`] for plain text.
    pub cate_name: String,
    /// 1 = live, 0 = offline, 2 = looping
    pub live_status: i64,
    /// Time the stream started, e.g. `2026-11-17 17:09:21`
    pub live_time: String,
    /// Current online popularity
    pub online: i64,
    pub attentions: i64,
    /// Tags set by the streamer, comma-separated
    pub tags: String,
    pub is_fold: bool,
    pub is_live_room_inline: i64,
    pub live_room_inline: serde_json::Value,
    pub rank_index: i64,
    pub rank_offset: i64,
    pub hit_columns: Vec<String>,
}

impl LiveRoomBrief {
    /// Strip the `<em>` highlight tags from `cate_name`.
    #[must_use]
    pub fn cate_name_text(&self) -> String {
        strip_em_tags(&self.cate_name)
    }

    /// Strip the `<em>` highlight tags from `title`.
    #[must_use]
    pub fn title_text(&self) -> String {
        strip_em_tags(&self.title)
    }
}

/// Strip `<em class="keyword">…</em>` from search results, keeping only the text.
pub(super) fn strip_em_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start..].find('>') {
            rest = &rest[start + end + 1..];
        } else {
            // 没有闭合的 `>`，把剩余部分原样保留
            rest = &rest[start..];
            break;
        }
    }
    out.push_str(rest);
    out
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayInfo {
    pub room_id: i64,
    pub short_id: i64,
    pub uid: i64,
    /// 1 = live, 0 = offline, 2 = looping
    pub live_status: i64,
    pub live_time: i64,
    /// This whole field is `null` when offline
    pub playurl_info: Option<LivePlayUrlInfo>,
    /// Whether "paid live" is enabled
    pub is_hidden: bool,
    pub encrypted: bool,
    pub pwd_verified: bool,
    pub all_special_types: Vec<serde_json::Value>,
}

impl LivePlayInfo {
    /// Flatten the four-level "protocol → format → codec → URL" structure into a
    /// single list.
    ///
    /// Returns an empty list when offline (`playurl_info` is `null`).
    #[must_use]
    pub fn streams(&self) -> Vec<LiveStream> {
        let Some(info) = &self.playurl_info else {
            return Vec::new();
        };
        let Some(playurl) = &info.playurl else {
            return Vec::new();
        };

        let mut out = Vec::new();
        for stream in &playurl.stream {
            for format in &stream.format {
                for codec in &format.codec {
                    for url in &codec.url_info {
                        out.push(LiveStream {
                            protocol: stream.protocol_name.clone(),
                            format: format.format_name.clone(),
                            codec: codec.codec_name.clone(),
                            quality: codec.current_qn,
                            // host 以 `/` 结尾，base_url 以 `/` 开头会拼出双斜杠，
                            // 这里统一裁掉一侧
                            url: format!(
                                "{}{}{}",
                                url.host.trim_end_matches('/'),
                                codec.base_url,
                                url.extra
                            ),
                            host: url.host.clone(),
                            extra: url.extra.clone(),
                            referer: info
                                .playurl
                                .as_ref()
                                .map(|p| p.referer.clone())
                                .unwrap_or_default(),
                        });
                    }
                }
            }
        }
        out
    }

    /// Prefer the HTTP-FLV URL (the first `flv` in [`Self::streams`]), or `None`.
    #[must_use]
    pub fn best_flv(&self) -> Option<LiveStream> {
        self.streams().into_iter().find(|s| s.format == "flv")
    }

    /// Prefer the HLS (m3u8) URL, or `None` if unavailable.
    #[must_use]
    pub fn best_hls(&self) -> Option<LiveStream> {
        self.streams()
            .into_iter()
            .find(|s| s.protocol == "http_hls")
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayUrlInfo {
    pub conf_json: String,
    pub playurl: Option<LivePlayUrl>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayUrl {
    /// `Referer` that must be sent when pulling the stream
    pub referer: String,
    pub cid: i64,
    /// Currently returned quality (numeric form)
    pub qn: i64,
    pub stream: Vec<LivePlayStream>,
    /// Names of each quality, e.g. `30000` → `Dolby`
    pub g_qn_desc: Vec<LiveQnDesc>,
    /// Explains why playback was downgraded, e.g. not logged in or offline
    pub p2p_data: serde_json::Value,
    pub dolby_qn: serde_json::Value,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveQnDesc {
    pub qn: i64,
    pub desc: String,
    pub hdr_desc: String,
    pub attr_desc: serde_json::Value,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayStream {
    /// `http_stream` (FLV) or `http_hls` (HLS)
    pub protocol_name: String,
    pub format: Vec<LivePlayFormat>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayFormat {
    /// `flv` / `ts` / `fmp4`
    pub format_name: String,
    pub codec: Vec<LivePlayCodec>,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayCodec {
    /// `avc` (H.264) or `hevc` (H.265)
    pub codec_name: String,
    /// Which qualities this codec provides
    pub accept_qn: Vec<i64>,
    /// Currently returned quality
    pub current_qn: i64,
    pub base_url: String,
    pub url_info: Vec<LivePlayUrlEntry>,
    /// Relative URL form (`base_url` is empty in some cases)
    pub url: String,
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LivePlayUrlEntry {
    /// Like `https://cn-xxx.bilivideo.com/`, ending with `/`
    pub host: String,
    /// Extra CDN parameters, like `?expires=...&sign=...`
    pub extra: String,
    /// Non-empty only in P2P scenarios
    pub stream_ttl: i64,
}

/// A single stream URL flattened by [`LivePlayInfo::streams`].
#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveStream {
    pub protocol: String,
    pub format: String,
    pub codec: String,
    pub quality: i64,
    /// Full URL that can be requested directly
    pub url: String,
    pub host: String,
    pub extra: String,
    /// `Referer` to send when requesting `url`
    pub referer: String,
}

impl LiveStream {
    /// Whether this is an HTTP-FLV stream (can be recorded directly with ffmpeg).
    #[must_use]
    pub fn is_flv(&self) -> bool {
        self.format == "flv"
    }

    /// Whether this is an HLS stream (the URL is an m3u8 playlist).
    ///
    /// The `fmp4` format is also HLS, only with a different segment container, so
    /// this checks the protocol name rather than the format name.
    #[must_use]
    pub fn is_hls(&self) -> bool {
        self.protocol == "http_hls"
    }
}

/// The `data` of `getWebAreaList`.
///
/// The actual category array is in `data.data` (`expid` is the A/B experiment id).
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveAreaList {
    pub expid: i64,
    pub data: Vec<LiveAreaParent>,
}

impl LiveAreaList {
    /// Flatten into one level: the parent category itself first, then all of its
    /// child categories.
    ///
    /// Returns `(parent, Option<child>)`; `None` means the entry is the parent
    /// category itself.
    #[must_use]
    pub fn flat(&self) -> Vec<(&LiveAreaParent, Option<&LiveAreaChild>)> {
        let mut out = Vec::new();
        for parent in &self.data {
            out.push((parent, None));
            for child in &parent.list {
                out.push((parent, Some(child)));
            }
        }
        out
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveAreaParent {
    /// Parent category id, **numeric**
    pub id: i64,
    pub name: String,
    pub list: Vec<LiveAreaChild>,
}

/// A child category.
///
/// In the API, a child category's `id` / `parent_id` are both **strings**
/// (`"86"` / `"2"`), inconsistent with the numeric parent category id.
/// `pk_status` / `lock_status` / `act_id` are also strings (mostly empty), while
/// `area_type` is numeric. The original types are kept here; use
/// [`LiveAreaChild::id_num`] when a numeric value is needed.
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct LiveAreaChild {
    pub id: String,
    pub parent_id: String,
    pub parent_name: String,
    pub name: String,
    pub pinyin: String,
    /// Legacy category id, still used by some old endpoints
    pub old_area_id: String,
    /// Activity id; an empty string means none
    pub act_id: String,
    pub pk_status: String,
    pub hot_status: i64,
    pub lock_status: String,
    /// Category icon
    pub pic: String,
    /// Industry category id, e.g. `2` (games) / `1` (entertainment)
    pub area_type: i64,
}

impl LiveAreaChild {
    /// Parse the string id into a number (`"86"` → `86`); returns `None` on failure.
    #[must_use]
    pub fn id_num(&self) -> Option<i64> {
        self.id.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::strip_em_tags;
    use super::*;

    #[test]
    fn rooms_accepts_array_and_object_shapes() {
        let array = LiveSearchResult {
            result: serde_json::json!([
                {"roomid": 1, "uname": "a", "title": "t"},
                {"roomid": 2, "uname": "b", "title": "u"}
            ]),
            ..Default::default()
        };
        assert_eq!(array.rooms().unwrap().len(), 2);
        assert_eq!(array.rooms().unwrap()[0].roomid, 1);

        let object = LiveSearchResult {
            result: serde_json::json!({"live_room": [{"roomid": 3}]}),
            ..Default::default()
        };
        assert_eq!(object.rooms().unwrap()[0].roomid, 3);

        let empty = LiveSearchResult::default();
        assert!(empty.rooms().unwrap().is_empty());

        let unexpected = LiveSearchResult {
            result: serde_json::json!({"rooms": []}),
            ..Default::default()
        };
        assert!(unexpected.rooms().is_err());
    }

    #[test]
    fn stream_url_join_avoids_double_slash() {
        let info = LivePlayInfo {
            playurl_info: Some(LivePlayUrlInfo {
                playurl: Some(LivePlayUrl {
                    referer: "https://live.bilibili.com/".to_string(),
                    stream: vec![LivePlayStream {
                        protocol_name: "http_stream".to_string(),
                        format: vec![LivePlayFormat {
                            format_name: "flv".to_string(),
                            codec: vec![LivePlayCodec {
                                codec_name: "avc".to_string(),
                                current_qn: 10000,
                                base_url: "/live-bvc/123/live_456.flv".to_string(),
                                url_info: vec![LivePlayUrlEntry {
                                    host: "https://cn-hbxy-cu-01.bilivideo.com/".to_string(),
                                    extra: "?expires=1&sign=abc".to_string(),
                                    stream_ttl: 0,
                                }],
                                ..Default::default()
                            }],
                        }],
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        };

        let streams = info.streams();
        assert_eq!(streams.len(), 1);
        assert_eq!(
            streams[0].url,
            "https://cn-hbxy-cu-01.bilivideo.com/live-bvc/123/live_456.flv?expires=1&sign=abc"
        );
        assert!(streams[0].is_flv());
        assert!(!streams[0].is_hls());
        assert_eq!(streams[0].referer, "https://live.bilibili.com/");
        assert!(info.best_flv().is_some());
    }

    #[test]
    fn fmp4_counts_as_hls_not_flv() {
        let info = LivePlayInfo {
            playurl_info: Some(LivePlayUrlInfo {
                playurl: Some(LivePlayUrl {
                    stream: vec![LivePlayStream {
                        protocol_name: "http_hls".to_string(),
                        format: vec![LivePlayFormat {
                            format_name: "fmp4".to_string(),
                            codec: vec![LivePlayCodec {
                                current_qn: 15000,
                                base_url: "/live-bvc/abc/index.m3u8".to_string(),
                                url_info: vec![LivePlayUrlEntry {
                                    host: "https://cn.bilivideo.com".to_string(),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            }],
                        }],
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        };

        let streams = info.streams();
        assert_eq!(
            streams[0].url,
            "https://cn.bilivideo.com/live-bvc/abc/index.m3u8"
        );
        assert!(streams[0].is_hls());
        assert!(!streams[0].is_flv());
        assert!(info.best_hls().is_some());
        assert!(info.best_flv().is_none());
    }

    #[test]
    fn offline_room_yields_no_streams() {
        let info = LivePlayInfo {
            live_status: 0,
            playurl_info: None,
            ..Default::default()
        };
        assert!(info.streams().is_empty());
        assert!(info.best_flv().is_none());
        assert!(info.best_hls().is_none());
    }

    #[test]
    fn area_list_deserializes_nested_ids() {
        // 真实形状：父 id 是数字，子 id / parent_id / pk_status 是字符串，
        // area_type 是数字，父分区没有 weight
        let raw = serde_json::json!({
            "expid": 13,
            "data": [
                {
                    "id": 2,
                    "name": "网游",
                    "list": [
                        {
                            "id": "86",
                            "parent_id": "2",
                            "parent_name": "网游",
                            "name": "英雄联盟",
                            "pinyin": "",
                            "old_area_id": "",
                            "act_id": "",
                            "hot_status": 0,
                            "pk_status": "",
                            "lock_status": "",
                            "pic": "http://i0.hdslb.com/bfs/vc/x.png",
                            "area_type": 2
                        }
                    ]
                }
            ]
        });
        let list: LiveAreaList = serde_json::from_value(raw).unwrap();
        assert_eq!(list.expid, 13);
        assert_eq!(list.data[0].id, 2);
        assert_eq!(list.data[0].list[0].id, "86");
        assert_eq!(list.data[0].list[0].id_num(), Some(86));
        assert_eq!(list.data[0].list[0].area_type, 2);

        let flat = list.flat();
        assert_eq!(flat.len(), 2);
        assert!(flat[0].1.is_none());
        assert_eq!(flat[1].1.unwrap().name, "英雄联盟");
    }

    #[test]
    fn area_child_id_num_tolerates_garbage() {
        let child = LiveAreaChild {
            id: "not-a-number".to_string(),
            ..Default::default()
        };
        assert_eq!(child.id_num(), None);
    }

    #[test]
    fn strips_em_tags_from_search_highlight() {
        let room = LiveRoomBrief {
            cate_name: r#"<em class="keyword">原神</em>"#.to_string(),
            title: r#"深渊<em class="keyword">原神</em>刷新"#.to_string(),
            ..Default::default()
        };
        assert_eq!(room.cate_name_text(), "原神");
        assert_eq!(room.title_text(), "深渊原神刷新");
    }

    #[test]
    fn strip_em_tags_keeps_plain_and_unclosed_text() {
        assert_eq!(strip_em_tags("英雄联盟"), "英雄联盟");
        assert_eq!(strip_em_tags(""), "");
        assert_eq!(strip_em_tags("a<b"), "a<b");
    }

    #[test]
    fn extracts_access_id_from_page_html() {
        let html = r#"<script>window._render_data_={"access_id":"JWT.abc.def","other":1}</script>"#;
        assert_eq!(extract_access_id(html).as_deref(), Some("JWT.abc.def"));

        // 冒号两侧有空白也能认
        let spaced = r#"{"access_id" :  "tok"}"#;
        assert_eq!(extract_access_id(spaced).as_deref(), Some("tok"));

        // 缺字段 / 空值 / 没有冒号都返回 None
        assert_eq!(extract_access_id("<html></html>"), None);
        assert_eq!(extract_access_id(r#"{"access_id":""}"#), None);
        assert_eq!(extract_access_id(r#"{"access_id"}"#), None);
        assert_eq!(extract_access_id(r#"{"access_id":123}"#), None);
    }

    #[test]
    fn area_room_list_reports_next_page() {
        let more = LiveRoomList {
            has_more: 1,
            list: vec![LiveAreaRoom::default()],
            ..Default::default()
        };
        assert!(more.has_next());

        let last = LiveRoomList {
            has_more: 0,
            list: vec![LiveAreaRoom::default()],
            ..Default::default()
        };
        assert!(!last.has_next());

        // has_more 说还有、但列表为空时不算有下一页，避免死循环
        let empty = LiveRoomList {
            has_more: 1,
            list: Vec::new(),
            ..Default::default()
        };
        assert!(!empty.has_next());
    }

    #[test]
    fn area_room_list_deserializes_real_shape() {
        let raw = serde_json::json!({
            "count": 0,
            "has_more": 1,
            "banner": [],
            "list": [{
                "roomid": 3_860_590,
                "uid": 294_709,
                "uname": "野生西瓜",
                "title": "我发现边混边赢会很舒服",
                "online": 54344,
                "area_v2_id": 86,
                "area_v2_name": "英雄联盟",
                "area_v2_parent_id": 2,
                "area_v2_parent_name": "网游",
                "parent_name": null
            }]
        });
        let list: LiveRoomList = serde_json::from_value(raw).unwrap();
        assert_eq!(list.list.len(), 1);
        let room = &list.list[0];
        assert_eq!(room.roomid, 3_860_590);
        assert_eq!(room.area_v2_name, "英雄联盟");
        assert_eq!(room.area_v2_parent_id, 2);
        assert_eq!(room.url(), "https://live.bilibili.com/3860590");
    }
}
