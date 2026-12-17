//! Request transport: query/form building, WBI signing, retries, and the
//! `get` / `post` entry points.

use super::{ApiTransport, BiliResponse, FormData, Params, is_wbi_failure};
use crate::device;
use crate::error::BiliError;
use crate::wbi::{WbiCache, signed_params_with_mixin};
use reqwest::RequestBuilder;
use reqwest::header::{COOKIE, ORIGIN, REFERER};
use serde::de::DeserializeOwned;
use std::time::Duration;

/// Encode `params` into `url`'s query string using the same percent-encoding
/// that WBI signs.
///
/// `reqwest`'s `.query()` uses `application/x-www-form-urlencoded`, which turns
/// spaces into `+`; that would not match the `%20` used when computing `w_rid`.
fn build_url(url: &str, params: &Params) -> Result<reqwest::Url, BiliError> {
    let mut parsed = reqwest::Url::parse(url).map_err(|e| BiliError::Parse(e.to_string()))?;
    let query = params.to_query_string();
    if !query.is_empty() {
        let full = match parsed.query() {
            Some(existing) if !existing.is_empty() => format!("{existing}&{query}"),
            _ => query,
        };
        parsed.set_query(Some(&full));
    }
    Ok(parsed)
}

/// Pick the browser headers for a Bilibili host.
///
/// The default client headers use `www.bilibili.com` everywhere, but the web
/// client sends a different `Referer` / `Origin` for the space, search,
/// passport and live pages. Those combos are part of the risk-control score, so
/// overwrite the defaults per request.
fn endpoint_headers(url: &reqwest::Url) -> (&'static str, &'static str) {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path();
    if host == "api.live.bilibili.com" || host == "live.bilibili.com" {
        ("https://live.bilibili.com/", "https://live.bilibili.com")
    } else if host == "passport.bilibili.com" || host == "passport.biligame.com" {
        (
            "https://passport.bilibili.com/login",
            "https://passport.bilibili.com",
        )
    } else if host.ends_with("search.bilibili.com") || path.contains("/wbi/search/") {
        (
            "https://search.bilibili.com/",
            "https://search.bilibili.com",
        )
    } else if path.starts_with("/x/space/") {
        ("https://space.bilibili.com/", "https://space.bilibili.com")
    } else {
        ("https://www.bilibili.com/", "https://www.bilibili.com")
    }
}

/// Attach the per-host `Referer` / `Origin` chosen by [`endpoint_headers`].
fn apply_endpoint_headers(req: RequestBuilder, url: &reqwest::Url) -> RequestBuilder {
    let (referer, origin) = endpoint_headers(url);
    req.header(REFERER, referer).header(ORIGIN, origin)
}

/// Business codes worth retrying: request frequency limits and IP bans.
///
/// `-352` (WBI failure) is handled by the WBI layer, which refreshes the key
/// instead of replaying the same signature.
fn is_rate_limit_code(value: &serde_json::Value) -> bool {
    matches!(
        value.get("code").and_then(serde_json::Value::as_i64),
        Some(-799 | -509 | -412)
    )
}

impl ApiTransport {
    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    async fn try_wbi_cache(&self) -> Option<String> {
        let cache = self.wbi_cache.read().await;
        cache
            .as_ref()
            .filter(|c| c.is_valid())
            .map(|c| c.mixin_key.clone())
    }

    /// Return the cached WBI `mixin_key`, fetching and caching it if needed.
    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn get_wbi_keys(&self) -> Result<String, BiliError> {
        if let Some(mixin_key) = self.try_wbi_cache().await {
            return Ok(mixin_key);
        }

        // Fetch without holding the lock so concurrent WBI requests are not
        // serialized behind this network call.
        let value = self
            .get_raw(
                "https://api.bilibili.com/x/web-interface/nav",
                Params::new(),
            )
            .await?;

        let img_url = value["data"]["wbi_img"]["img_url"]
            .as_str()
            .ok_or_else(|| BiliError::Parse("wbi_img.img_url missing".into()))?;
        let sub_url = value["data"]["wbi_img"]["sub_url"]
            .as_str()
            .ok_or_else(|| BiliError::Parse("wbi_img.sub_url missing".into()))?;

        let img_key = img_url
            .rsplit('/')
            .next()
            .and_then(|s| s.split('.').next())
            .ok_or_else(|| BiliError::Parse("invalid img_url format".into()))?;

        let sub_key = sub_url
            .rsplit('/')
            .next()
            .and_then(|s| s.split('.').next())
            .ok_or_else(|| BiliError::Parse("invalid sub_url format".into()))?;

        let cache = WbiCache::with_ttl(img_key, sub_key, self.wbi_ttl)?;
        let mixin_key = cache.mixin_key.clone();

        // Double-check: another task may have refreshed the cache while we
        // were fetching. Prefer whichever value is already there.
        let mut guard = self.wbi_cache.write().await;
        if let Some(ref existing) = *guard
            && existing.is_valid()
        {
            return Ok(existing.mixin_key.clone());
        }
        *guard = Some(cache);

        Ok(mixin_key)
    }

    fn with_cookie(
        &self,
        req: RequestBuilder,
        url: &reqwest::Url,
    ) -> Result<RequestBuilder, BiliError> {
        let cookie_header = self
            .cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?
            .build_cookie_header_for(url);
        if let Some(cookie) = cookie_header {
            Ok(req.header(COOKIE, cookie))
        } else {
            Ok(req)
        }
    }

    /// Send a request, optionally retrying transient failures.
    ///
    /// `retryable` must be `false` for non-idempotent requests (POST): a 5xx or
    /// timeout may mean the server already applied the action, and retrying
    /// would duplicate comments/danmaku/coins.
    async fn send_retry<F>(
        &self,
        url: &str,
        build: F,
        retryable: bool,
    ) -> Result<reqwest::Response, BiliError>
    where
        F: Fn() -> RequestBuilder,
    {
        let parsed = reqwest::Url::parse(url).map_err(|e| BiliError::Parse(e.to_string()))?;
        let max_attempts: u32 = if retryable { 3 } else { 1 };
        let mut delay = Duration::from_millis(100);
        let mut rate_limit_delay = Duration::from_secs(1);
        for attempt in 0..max_attempts {
            let req = apply_endpoint_headers(self.with_cookie(build(), &parsed)?, &parsed);
            match req.send().await {
                Ok(resp) => {
                    // Auto-export Set-Cookie from the response URL's domain.
                    {
                        let headers = resp.headers().clone();
                        let response_url = resp.url().clone();
                        if let Ok(mut store) = self.cookie_store.lock() {
                            store.update_from_response(&response_url, &headers);
                        }
                    }
                    let status = resp.status();
                    let rate_limited = status == reqwest::StatusCode::PRECONDITION_FAILED
                        || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
                    let transient = status.is_server_error() || rate_limited;
                    if transient && retryable && attempt + 1 < max_attempts {
                        // 412/429 are Bilibili risk-control throttles and need
                        // a real backoff; 5xx recovers quickly.
                        if rate_limited {
                            tokio::time::sleep(rate_limit_delay).await;
                            rate_limit_delay *= 2;
                        } else {
                            tokio::time::sleep(delay).await;
                            delay *= 2;
                        }
                        continue;
                    }
                    // A cross-site redirect is stopped by the redirect policy;
                    // surface it instead of following without cookies or, worse,
                    // forwarding the Cookie header to an unrelated host.
                    if status.is_redirection() {
                        return Err(BiliError::Parse(format!(
                            "cross-site redirect blocked for cookie safety: {}",
                            resp.url()
                        )));
                    }
                    // Surface 4xx/5xx (e.g. 412 rate limiting, which returns
                    // HTML) as an HTTP error instead of a confusing JSON error.
                    if status == reqwest::StatusCode::PRECONDITION_FAILED
                        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                    {
                        return Err(BiliError::RateLimited);
                    }
                    if !status.is_success() {
                        return Err(resp.error_for_status().unwrap_err().into());
                    }
                    return Ok(resp);
                }
                Err(e)
                    if retryable
                        && attempt + 1 < max_attempts
                        && (e.is_timeout() || e.is_connect()) =>
                {
                    tokio::time::sleep(delay).await;
                    delay *= 2;
                }
                Err(e) => return Err(e.into()),
            }
        }
        // The loop always returns; this is a defensive fallback rather than a
        // panic if the retry bounds are ever changed.
        Err(BiliError::RetryExhausted {
            attempts: max_attempts,
        })
    }

    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    async fn invalidate_wbi_cache(&self) {
        *self.wbi_cache.write().await = None;
    }

    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_get_raw(
        &self,
        url: &str,
        params: Params,
    ) -> Result<serde_json::Value, BiliError> {
        let mut mixin_key = self.get_wbi_keys().await?;
        for attempt in 0..2 {
            let signed = signed_params_with_mixin(&params, &mixin_key);
            let raw = self.get_raw(url, signed).await?;
            if attempt == 0 && is_wbi_failure(&raw) {
                // Keys rotate daily; a stale cached key makes Bilibili return
                // -352/-403 or a `v_voucher`. Refresh once and retry.
                self.invalidate_wbi_cache().await;
                mixin_key = self.get_wbi_keys().await?;
                continue;
            }
            return Ok(raw);
        }
        Err(BiliError::RetryExhausted { attempts: 2 })
    }

    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_get<T: DeserializeOwned>(
        &self,
        url: &str,
        params: Params,
    ) -> Result<BiliResponse<T>, BiliError> {
        let raw = self.wbi_get_raw(url, params).await?;
        if is_wbi_failure(&raw) {
            return Err(BiliError::RateLimited);
        }
        Ok(serde_json::from_value(raw)?)
    }

    /// WBI-signed GET with the `dm_img_*` fingerprint params appended.
    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_get_dm<T: DeserializeOwned>(
        &self,
        url: &str,
        params: Params,
    ) -> Result<BiliResponse<T>, BiliError> {
        self.wbi_get(url, params.append(device::dm_img_params()))
            .await
    }

    /// WBI-signed GET returning the raw body (protobuf danmaku segments).
    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_get_bytes(
        &self,
        url: &str,
        params: Params,
    ) -> Result<Vec<u8>, BiliError> {
        let mut mixin_key = self.get_wbi_keys().await?;
        for attempt in 0..2 {
            let signed = signed_params_with_mixin(&params, &mixin_key);
            let signed_url = build_url(url, &signed)?;
            match self.get_bytes(signed_url.as_str()).await {
                Ok(bytes) => {
                    // A stale key can come back as HTTP 200 + a JSON error body.
                    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                        && is_wbi_failure(&value)
                    {
                        if attempt == 0 {
                            self.invalidate_wbi_cache().await;
                            mixin_key = self.get_wbi_keys().await?;
                            continue;
                        }
                        return Err(BiliError::RateLimited);
                    }
                    return Ok(bytes);
                }
                Err(BiliError::RateLimited) if attempt == 0 => {
                    self.invalidate_wbi_cache().await;
                    mixin_key = self.get_wbi_keys().await?;
                }
                Err(error) => return Err(error),
            }
        }
        Err(BiliError::RetryExhausted { attempts: 2 })
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        url: &str,
        params: Params,
    ) -> Result<BiliResponse<T>, BiliError> {
        let raw = self.get_raw(url, params).await?;
        Ok(serde_json::from_value(raw)?)
    }

    pub async fn get_raw(&self, url: &str, params: Params) -> Result<serde_json::Value, BiliError> {
        let url = build_url(url, &params)?;
        let mut delay = Duration::from_secs(1);
        for attempt in 0..3 {
            let resp = self
                .send_retry(url.as_str(), || self.http.get(url.clone()), true)
                .await?;
            let raw: serde_json::Value = resp.json().await?;
            // `-799` / `-509` / `-412` are IP-level rate limits; back off like
            // the web client instead of surfacing them immediately.
            if attempt < 2 && is_rate_limit_code(&raw) {
                tokio::time::sleep(delay).await;
                delay *= 2;
                continue;
            }
            return Ok(raw);
        }
        Err(BiliError::RetryExhausted { attempts: 3 })
    }

    /// Fetch a URL and return the body as text.
    ///
    /// Used by endpoints that are gated behind a token scraped out of an HTML
    /// page rather than served by the JSON API (see `live::LiveClient`).
    #[cfg(feature = "live")]
    pub(crate) async fn get_text(&self, url: &str, params: Params) -> Result<String, BiliError> {
        let url = build_url(url, &params)?;
        let resp = self
            .send_retry(
                url.as_str(),
                || {
                    self.http
                        .get(url.clone())
                        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml")
                },
                true,
            )
            .await?;
        Ok(resp.text().await?)
    }

    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_post_raw(
        &self,
        url: &str,
        params: Params,
        form: &FormData,
    ) -> Result<serde_json::Value, BiliError> {
        let mixin_key = self.get_wbi_keys().await?;
        let signed = signed_params_with_mixin(&params, &mixin_key);
        let url = build_url(url, &signed)?;
        let resp = self
            .send_retry(
                url.as_str(),
                || self.http.post(url.clone()).form(form),
                false,
            )
            .await?;
        let raw: serde_json::Value = resp.json().await?;
        if is_wbi_failure(&raw) {
            // POST is not idempotent, so never resend it (a retry could
            // duplicate a comment/danmaku/coin). Just drop the stale key so the
            // next user-triggered call signs with fresh credentials.
            self.invalidate_wbi_cache().await;
        }
        Ok(raw)
    }

    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_post<T: DeserializeOwned>(
        &self,
        url: &str,
        params: Params,
        form: &FormData,
    ) -> Result<BiliResponse<T>, BiliError> {
        let raw = self.wbi_post_raw(url, params, form).await?;
        if is_wbi_failure(&raw) {
            return Err(BiliError::RateLimited);
        }
        Ok(serde_json::from_value(raw)?)
    }

    /// WBI-signed POST with the `dm_img_*` fingerprint params appended.
    #[allow(dead_code)] // only used by feature-gated WBI endpoints
    pub(crate) async fn wbi_post_dm<T: DeserializeOwned>(
        &self,
        url: &str,
        params: Params,
        form: &FormData,
    ) -> Result<BiliResponse<T>, BiliError> {
        self.wbi_post(url, params.append(device::dm_img_params()), form)
            .await
    }

    pub async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, BiliError> {
        let resp = self.send_retry(url, || self.http.get(url), true).await?;
        Ok(resp.bytes().await?.to_vec())
    }

    #[must_use]
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// HTTP client for large file downloads.
    ///
    /// Unlike [`Self::http`] it has no total-request timeout (only a 60s read
    /// timeout), so slow multi-hundred-MB downloads are not cut off.
    #[must_use]
    pub fn download_http(&self) -> &reqwest::Client {
        &self.download_http
    }

    pub async fn post<T: DeserializeOwned>(
        &self,
        url: &str,
        form: &FormData,
    ) -> Result<BiliResponse<T>, BiliError> {
        let resp = self
            .send_retry(url, || self.http.post(url).form(form), false)
            .await?;
        Ok(resp.json().await?)
    }

    /// POST with all parameters in the query string and an empty body.
    ///
    /// Used by `GenWebTicket`, which is a POST but only reads query params.
    #[allow(dead_code)] // only used by the device bootstrap
    pub(crate) async fn post_query_raw(
        &self,
        url: &str,
        params: Params,
    ) -> Result<serde_json::Value, BiliError> {
        let url = build_url(url, &params)?;
        let resp = self
            .send_retry(url.as_str(), || self.http.post(url.clone()), false)
            .await?;
        Ok(resp.json().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_url_preserves_percent_encoding_for_wbi() {
        let params = Params::new().push("keyword", "one one four");
        let url = build_url(
            "https://api.bilibili.com/x/web-interface/wbi/search/all/v2",
            &params,
        )
        .unwrap();
        assert_eq!(url.query(), Some("keyword=one%20one%20four"));
        // `reqwest`'s form encoding would have produced `one+one+four`.
        assert!(!url.as_str().contains('+'));
    }

    #[test]
    fn build_url_appends_to_existing_query() {
        let params = Params::new().push("a", "1");
        let url = build_url("https://example.com/x?existing=1", &params).unwrap();
        assert_eq!(url.query(), Some("existing=1&a=1"));
    }
}
