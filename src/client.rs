//! Core HTTP client: shared plumbing, request transport, and identity.
//!
//! [`BiliClient`] is the single entry point every domain client is built on.
//! Its implementation is split by concern:
//!
//! - `builder` — [`BiliClientBuilder`], timeouts, headers, redirect policy;
//! - `response` — the [`BiliResponse`] envelope;
//! - `params` — query/form construction ([`Params`], [`FormBuilder`]);
//! - `transport` — WBI signing, retries, and the `get` / `post` entry points;
//! - `auth` — cookie parsing/persistence, `csrf`, `is_logged_in`, buvid.
//!
//! What stays here is the type definitions, construction ([`BiliClient::new`] /
//! [`BiliClient::builder`]) and the per-domain accessors (`client.video()`, …).

mod auth;
mod builder;
mod params;
mod response;
mod transport;

pub use builder::BiliClientBuilder;
#[cfg(test)]
pub(crate) use params::percent_encode;
pub use params::{FormBuilder, FormData, Params};
pub use response::BiliResponse;

use crate::cookie::SharedCookieStore;
use crate::error::BiliError;
use crate::wbi::WbiCache;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

const BUVID_SPI_URL: &str = "https://api.bilibili.com/x/frontend/finger/spi";

fn is_bilibili_host(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        host == "bilibili.com"
            || host.ends_with(".bilibili.com")
            || host == "biligame.com"
            || host.ends_with(".biligame.com")
    })
}

#[derive(Clone)]
pub struct BiliClient {
    pub(crate) inner: Arc<ApiTransport>,
}

/// Shared plumbing behind [`BiliClient`] and the per-feature API clients.
///
/// Crate-internal: users go through [`BiliClient`] and the `xxx()` accessors,
/// never through this type.
#[derive(Clone)]
pub(crate) struct ApiTransport {
    pub(crate) http: reqwest::Client,
    /// Client without a total-request timeout, used for large downloads.
    pub(crate) download_http: reqwest::Client,
    pub(crate) cookie_store: SharedCookieStore,
    pub(crate) wbi_cache: Arc<RwLock<Option<WbiCache>>>,
    pub(crate) wbi_ttl: Duration,
    /// Per-area gaia tokens (`w_webid`) for live endpoints.
    #[cfg(feature = "live")]
    pub(crate) webid_cache: Arc<crate::live::WebidCache>,
}

impl BiliClient {
    pub fn new() -> Result<Self, BiliError> {
        BiliClientBuilder::default().build()
    }

    #[must_use]
    pub fn builder() -> BiliClientBuilder {
        BiliClientBuilder::default()
    }

    #[cfg(feature = "video")]
    #[must_use]
    pub fn video(&self) -> crate::video::VideoClient {
        crate::video::VideoClient::new(self.inner.clone())
    }

    #[cfg(feature = "user")]
    #[must_use]
    pub fn user(&self) -> crate::user::UserClient {
        crate::user::UserClient::new(self.inner.clone())
    }

    #[cfg(feature = "search")]
    #[must_use]
    pub fn search(&self) -> crate::search::SearchClient {
        crate::search::SearchClient::new(self.inner.clone())
    }

    #[cfg(feature = "comment")]
    #[must_use]
    pub fn comment(&self) -> crate::comment::CommentClient {
        crate::comment::CommentClient::new(self.inner.clone())
    }

    #[cfg(feature = "fav")]
    #[must_use]
    pub fn fav(&self) -> crate::fav::FavClient {
        crate::fav::FavClient::new(self.inner.clone())
    }

    #[cfg(feature = "danmaku")]
    #[must_use]
    pub fn danmaku(&self) -> crate::danmaku::DanmakuClient {
        crate::danmaku::DanmakuClient::new(self.inner.clone())
    }

    #[cfg(feature = "audio")]
    #[must_use]
    pub fn audio(&self) -> crate::audio::AudioClient {
        crate::audio::AudioClient::new(self.inner.clone())
    }

    #[cfg(feature = "history")]
    #[must_use]
    pub fn history(&self) -> crate::history::HistoryClient {
        crate::history::HistoryClient::new(self.inner.clone())
    }

    #[cfg(feature = "login")]
    #[must_use]
    pub fn login(&self) -> crate::login::LoginClient {
        crate::login::LoginClient::new(self.inner.clone())
    }

    #[cfg(feature = "subtitle")]
    #[must_use]
    pub fn subtitle(&self) -> crate::subtitle::SubtitleClient {
        crate::subtitle::SubtitleClient::new(self.inner.clone())
    }

    #[cfg(feature = "action")]
    #[must_use]
    pub fn action(&self) -> crate::action::ActionClient {
        crate::action::ActionClient::new(self.inner.clone())
    }

    #[cfg(feature = "live")]
    #[must_use]
    pub fn live(&self) -> crate::live::LiveClient {
        crate::live::LiveClient::new(self.inner.clone())
    }

    #[cfg(feature = "dynamic")]
    #[must_use]
    pub fn dynamic(&self) -> crate::dynamic::DynamicClient {
        crate::dynamic::DynamicClient::new(self.inner.clone())
    }

    #[cfg(feature = "message")]
    #[must_use]
    pub fn message(&self) -> crate::message::MessageClient {
        crate::message::MessageClient::new(self.inner.clone())
    }
}

/// Public transport entry points, delegating to the shared `ApiTransport`.
///
/// Domain clients talk to `ApiTransport` directly; these wrappers keep the
/// `BiliClient` surface stable for library users and the CLI.
impl BiliClient {
    /// Send a GET request and deserialize the JSON envelope.
    ///
    /// # Errors
    ///
    /// Propagates transport errors and JSON decode errors.
    pub async fn get<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        params: Params,
    ) -> Result<BiliResponse<T>, BiliError> {
        self.inner.get(url, params).await
    }

    /// Send a GET request and return the raw JSON value.
    ///
    /// # Errors
    ///
    /// Propagates transport errors and JSON decode errors.
    pub async fn get_raw(&self, url: &str, params: Params) -> Result<serde_json::Value, BiliError> {
        self.inner.get_raw(url, params).await
    }

    /// Send a POST request with a form body.
    ///
    /// # Errors
    ///
    /// Propagates transport errors and JSON decode errors.
    pub async fn post<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        form: &FormData,
    ) -> Result<BiliResponse<T>, BiliError> {
        self.inner.post(url, form).await
    }

    /// Fetch a URL body as bytes.
    ///
    /// # Errors
    ///
    /// Propagates transport errors.
    pub async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, BiliError> {
        self.inner.get_bytes(url).await
    }

    /// The shared HTTP client.
    #[must_use]
    pub fn http(&self) -> &reqwest::Client {
        self.inner.http()
    }

    /// HTTP client for large file downloads (no total-request timeout).
    #[must_use]
    pub fn download_http(&self) -> &reqwest::Client {
        self.inner.download_http()
    }

    /// Flush pending cookie changes to disk.
    pub fn flush_cookies(&self) {
        self.inner.flush_cookies();
    }

    /// Parse cookies from a URL's query parameters.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::Parse`] for an invalid URL, or
    /// [`BiliError::CookieBuild`] if the cookie store lock is poisoned.
    pub fn parse_cookies(&self, url: &str) -> Result<(), BiliError> {
        self.inner.parse_cookies(url)
    }

    /// Parse a raw `Cookie` header string into the store.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::CookieBuild`] if the cookie store lock is poisoned.
    pub fn parse_cookie_string(&self, cookies: &str) -> Result<(), BiliError> {
        self.inner.parse_cookie_string(cookies)
    }

    /// Get the CSRF token (`bili_jct`).
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::CsrfNotFound`] when missing, or
    /// [`BiliError::CookieBuild`] if the cookie store lock is poisoned.
    pub fn csrf(&self) -> Result<String, BiliError> {
        self.inner.csrf()
    }

    /// Whether a non-expired `SESSDATA` cookie is present.
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        self.inner.is_logged_in()
    }

    /// Current logged-in user id (`DedeUserID` cookie).
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::CookieBuild`] if the store lock is poisoned, or
    /// [`BiliError::Parse`] if `DedeUserID` is missing or not an integer.
    pub fn current_uid(&self) -> Result<i64, BiliError> {
        self.inner.current_uid()
    }

    /// Fetch and store the `buvid3` / `buvid4` device cookies if absent.
    ///
    /// # Errors
    ///
    /// Propagates transport errors and cookie-store lock failures.
    pub async fn bootstrap_buvid(&self) -> Result<(), BiliError> {
        self.inner.bootstrap_buvid().await
    }
}

/// Detect a WBI signature failure.
///
/// Bilibili may return `code: -352/-403`, or HTTP 200 with a `v_voucher` in
/// `data`; both mean the cached `mixin_key` is stale.
fn is_wbi_failure(value: &serde_json::Value) -> bool {
    let code = value
        .get("code")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    if matches!(code, -352 | -403) {
        return true;
    }
    value
        .get("data")
        .and_then(|data| data.get("v_voucher"))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|voucher| !voucher.is_empty())
}

/// Extract `data.b_3` / `data.b_4` from the fingerprint endpoint.
fn parse_buvid(value: &serde_json::Value) -> Option<(String, Option<String>)> {
    let buvid3 = value.get("data")?.get("b_3")?.as_str()?.to_string();
    if buvid3.is_empty() {
        return None;
    }
    let buvid4 = value
        .get("data")
        .and_then(|d| d.get("b_4"))
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Some((buvid3, buvid4))
}

/// A Bilibili user id (`mid`).
///
/// Kept as a distinct type so a user id cannot be silently passed where an
/// unrelated `i64` (aid, cid, folder id, …) is expected. Bilibili returns the
/// same logical id as either a number or a numeric string, so deserialization
/// accepts both.
///
/// ```
/// use bili::Mid;
///
/// let mid: Mid = serde_json::from_str("\"213\"").unwrap();
/// assert_eq!(mid, Mid(213));
/// assert_eq!(*mid, 213);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Mid(pub i64);

impl<'de> Deserialize<'de> for Mid {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error as _;

        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Number(i64),
            Text(String),
        }

        match Repr::deserialize(deserializer)? {
            Repr::Number(value) => Ok(Self(value)),
            Repr::Text(text) => text
                .parse()
                .map(Self)
                .map_err(|e| D::Error::custom(format!("invalid mid {text:?}: {e}"))),
        }
    }
}

impl From<i64> for Mid {
    fn from(value: i64) -> Self {
        Self(value)
    }
}

impl From<Mid> for i64 {
    fn from(value: Mid) -> Self {
        value.0
    }
}

impl std::str::FromStr for Mid {
    type Err = std::num::ParseIntError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse().map(Self)
    }
}

impl std::ops::Deref for Mid {
    type Target = i64;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for Mid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq<i64> for Mid {
    fn eq(&self, other: &i64) -> bool {
        self.0 == *other
    }
}

impl PartialEq<Mid> for i64 {
    fn eq(&self, other: &Mid) -> bool {
        *self == other.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_buvid_extracts_both_values() {
        let value = serde_json::json!({"code": 0, "data": {"b_3": "b3-value", "b_4": "b4-value"}});
        assert_eq!(
            parse_buvid(&value),
            Some(("b3-value".to_string(), Some("b4-value".to_string())))
        );
    }

    #[test]
    fn parse_buvid_tolerates_missing_or_empty_values() {
        assert_eq!(
            parse_buvid(&serde_json::json!({"data": {"b_4": "b4"}})),
            None
        );
        assert_eq!(
            parse_buvid(&serde_json::json!({"data": {"b_3": "", "b_4": "b4"}})),
            None
        );
        assert_eq!(
            parse_buvid(&serde_json::json!({"data": {"b_3": "b3"}})),
            Some(("b3".to_string(), None))
        );
    }

    #[test]
    fn client_builder_custom() {
        use std::time::{SystemTime, UNIX_EPOCH};

        // Never point tests at the user's real cookie jar.
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let cookie_path = std::env::temp_dir().join(format!("bili_client_test_{ts}.json"));

        let client = BiliClientBuilder::default()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(5))
            .wbi_ttl(Duration::from_mins(30))
            .cookie_path(cookie_path.clone())
            .build()
            .unwrap();
        assert_eq!(client.inner.wbi_ttl, Duration::from_mins(30));
        drop(client);
        let _ = std::fs::remove_file(cookie_path);
    }

    #[test]
    fn recognizes_bilibili_hosts_for_redirects() {
        assert!(is_bilibili_host(
            &reqwest::Url::parse("https://api.bilibili.com/x").unwrap()
        ));
        assert!(is_bilibili_host(
            &reqwest::Url::parse("https://www.bilibili.com/").unwrap()
        ));
        assert!(is_bilibili_host(
            &reqwest::Url::parse("https://passport.biligame.com/").unwrap()
        ));
        assert!(!is_bilibili_host(
            &reqwest::Url::parse("https://evilbilibili.com/").unwrap()
        ));
        assert!(!is_bilibili_host(
            &reqwest::Url::parse("https://example.com/").unwrap()
        ));
    }

    #[test]
    fn detects_wbi_failures() {
        assert!(is_wbi_failure(
            &serde_json::json!({"code": -352, "message": "risk"})
        ));
        assert!(is_wbi_failure(
            &serde_json::json!({"code": -403, "message": "denied"})
        ));
        assert!(is_wbi_failure(
            &serde_json::json!({"code": 0, "data": {"v_voucher": "voucher_x"}})
        ));
        assert!(!is_wbi_failure(
            &serde_json::json!({"code": 0, "data": {"v_voucher": ""}})
        ));
        assert!(!is_wbi_failure(
            &serde_json::json!({"code": 0, "data": {"v_voucher": null}})
        ));
        assert!(!is_wbi_failure(
            &serde_json::json!({"code": -101, "message": "not logged in"})
        ));
        assert!(!is_wbi_failure(
            &serde_json::json!({"code": 0, "data": {"list": []}})
        ));
    }
}
