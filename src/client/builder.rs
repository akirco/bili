//! `BiliClientBuilder`: timeouts, headers, cookie path and the redirect policy.

use super::{ApiTransport, BiliClient, is_bilibili_host};
use crate::cookie::{default_cookie_path, new_shared};
use crate::error::BiliError;
use reqwest::ClientBuilder as ReqwestClientBuilder;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

/// Fill in default `User-Agent` / `Referer` without clobbering explicit
/// `.header(...)` values (a caller-supplied header always wins).
fn apply_default_headers(
    mut headers: HeaderMap,
    user_agent: &'static str,
    referer: &'static str,
) -> HeaderMap {
    headers
        .entry(USER_AGENT)
        .or_insert_with(|| HeaderValue::from_static(user_agent));
    headers
        .entry("Referer")
        .or_insert_with(|| HeaderValue::from_static(referer));
    headers
}

/// Configures a [`BiliClient`]; see [`BiliClient::builder`].
pub struct BiliClientBuilder {
    timeout: Duration,
    connect_timeout: Duration,
    headers: HeaderMap,
    user_agent: &'static str,
    referer: &'static str,
    wbi_ttl: Duration,
    cookie_path: PathBuf,
}

impl Default for BiliClientBuilder {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            headers: HeaderMap::new(),
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            referer: "https://www.bilibili.com",
            wbi_ttl: Duration::from_hours(6),
            cookie_path: default_cookie_path(),
        }
    }
}

/// Install the rustls crypto provider used by the default `rustls` feature.
///
/// reqwest is built with `rustls-no-provider`, so it picks up the
/// process-default provider. The default `rustls` feature compiles and installs
/// `ring`; users who want a different provider enable `rustls-no-provider`
/// instead and install theirs before building the client.
#[cfg(feature = "rustls")]
fn install_rustls_provider() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        #[allow(deprecated)] // ring has no post-quantum support yet, but avoids aws-lc-rs
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(not(feature = "rustls"))]
fn install_rustls_provider() {}

impl BiliClientBuilder {
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    #[must_use]
    pub fn user_agent(mut self, user_agent: &'static str) -> Self {
        self.user_agent = user_agent;
        self
    }

    #[must_use]
    pub fn referer(mut self, referer: &'static str) -> Self {
        self.referer = referer;
        self
    }

    /// Add a header. Explicit headers are not overwritten by the default
    /// `User-Agent` / `Referer`.
    #[must_use]
    pub fn header<K, V>(mut self, key: K, value: V) -> Self
    where
        K: reqwest::header::IntoHeaderName,
        V: Into<HeaderValue>,
    {
        self.headers.insert(key, value.into());
        self
    }

    #[must_use]
    pub fn wbi_ttl(mut self, ttl: Duration) -> Self {
        self.wbi_ttl = ttl;
        self
    }

    /// Cookie persistence file path (defaults to `~/.config/bili/cookies.json`).
    #[must_use]
    pub fn cookie_path(mut self, path: PathBuf) -> Self {
        self.cookie_path = path;
        self
    }

    /// Build the shared HTTP clients and cookie store.
    ///
    /// # Errors
    ///
    /// Returns a [`BiliError`] if reqwest cannot construct the HTTP client.
    pub fn build(self) -> Result<BiliClient, BiliError> {
        install_rustls_provider();
        let headers = apply_default_headers(self.headers, self.user_agent, self.referer);

        let http = ReqwestClientBuilder::new()
            .default_headers(headers.clone())
            .timeout(self.timeout)
            .connect_timeout(self.connect_timeout)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 10 {
                    return attempt.error("too many redirects");
                }
                let Some(previous) = attempt.previous().last() else {
                    return attempt.follow();
                };
                let next = attempt.url();
                let same_origin = previous.scheme() == next.scheme()
                    && previous.host_str() == next.host_str()
                    && previous.port_or_known_default() == next.port_or_known_default();
                // Allow redirects inside Bilibili domains (cookies are scoped
                // to .bilibili.com); stop cross-site redirects so the Cookie
                // header is never forwarded to an unrelated host.
                let both_bilibili = is_bilibili_host(previous) && is_bilibili_host(next);
                if same_origin || both_bilibili {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()?;

        // `ClientBuilder::timeout` covers the whole response body, which would
        // abort a large video download after 30 seconds. Downloads get their
        // own client with only a read timeout.
        let download_http = ReqwestClientBuilder::new()
            .default_headers(headers)
            // The CDN answers a Range request with a 302 to another host, and
            // that host rejects a request whose Referer is the CDN itself:
            // keep the site referer we set instead of letting reqwest rewrite
            // it to the previous URL on redirect.
            .referer(false)
            .connect_timeout(self.connect_timeout)
            .read_timeout(Duration::from_secs(60))
            .build()?;

        Ok(BiliClient {
            inner: Arc::new(ApiTransport {
                http,
                download_http,
                cookie_store: new_shared(self.cookie_path),
                wbi_cache: Arc::new(RwLock::new(None)),
                wbi_ttl: self.wbi_ttl,
                #[cfg(feature = "live")]
                webid_cache: Arc::new(crate::live::WebidCache::new()),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_documented_ones() {
        let builder = BiliClientBuilder::default();
        assert_eq!(builder.timeout, Duration::from_secs(30));
        assert_eq!(builder.connect_timeout, Duration::from_secs(10));
        assert_eq!(builder.wbi_ttl, Duration::from_hours(6));

        let headers = apply_default_headers(HeaderMap::new(), "ua-default", "referer-default");
        assert_eq!(headers.get(USER_AGENT).unwrap(), "ua-default");
        assert_eq!(headers.get("Referer").unwrap(), "referer-default");
    }

    #[test]
    fn explicit_headers_are_not_overwritten_by_defaults() {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static("ua-custom"));
        headers.insert("Referer", HeaderValue::from_static("referer-custom"));
        let headers = apply_default_headers(headers, "ua-default", "referer-default");
        assert_eq!(headers.get(USER_AGENT).unwrap(), "ua-custom");
        assert_eq!(headers.get("Referer").unwrap(), "referer-custom");
    }
}
