//! Identity: cookie parsing and persistence, CSRF token, login state, buvid.

use super::{ApiTransport, BUVID_SPI_URL, Params, parse_buvid};
use crate::device;
use crate::error::BiliError;
use crate::wbi::WbiCache;

impl ApiTransport {
    /// Flush pending cookie changes to disk.
    ///
    /// Normally this happens in `CookieStore::drop`, but the CLI calls
    /// `std::process::exit` on API errors, which skips destructors.
    pub fn flush_cookies(&self) {
        if let Ok(mut store) = self.cookie_store.lock() {
            store.flush();
        }
    }

    /// Parse cookies from a URL's query parameters.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::Parse`] if `url` is not a valid URL, or
    /// [`BiliError::CookieBuild`] if the cookie store lock is poisoned.
    pub fn parse_cookies(&self, url: &str) -> Result<(), BiliError> {
        let parsed = reqwest::Url::parse(url).map_err(|e| BiliError::Parse(e.to_string()))?;
        self.cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?
            .set_from_url(&parsed);
        Ok(())
    }

    /// Parse a `Cookie` header string (`SESSDATA=x; bili_jct=y`) into the store.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::CookieBuild`] if the cookie store lock is poisoned.
    pub fn parse_cookie_string(&self, cookies: &str) -> Result<(), BiliError> {
        self.cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?
            .set_from_cookie_string(cookies);
        Ok(())
    }

    /// Get CSRF token from cookie store.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::CsrfNotFound`] when not logged in or `bili_jct`
    /// is missing, or [`BiliError::CookieBuild`] if the store lock is poisoned.
    pub fn csrf(&self) -> Result<String, BiliError> {
        let token = self
            .cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?
            .csrf_token()
            .to_string();
        if token.is_empty() {
            Err(BiliError::CsrfNotFound)
        } else {
            Ok(token)
        }
    }

    /// Check if the user is logged in.
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        self.cookie_store.lock().is_ok_and(|s| s.is_logged_in())
    }

    /// Current logged-in user id (`DedeUserID` cookie).
    ///
    /// This is identity state, not a user API call, so it lives on the
    /// transport layer rather than `UserClient`.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::CookieBuild`] if the store lock is poisoned, or
    /// [`BiliError::Parse`] if `DedeUserID` is missing or not an integer.
    pub fn current_uid(&self) -> Result<i64, BiliError> {
        let uid = self
            .cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?
            .get("DedeUserID")
            .map(String::from);
        uid.and_then(|s| s.parse().ok())
            .ok_or(BiliError::Parse("Cannot get current user UID".into()))
    }

    /// Ensure the device cookies exist and refresh the anonymous `bili_ticket`.
    ///
    /// The web client derives a dozen device cookies (`buvid3`/`buvid4`,
    /// `_uuid`, `buvid_fp`, `b_lsid`, …) at first load. Missing ones are
    /// created here and persisted in the cookie jar; values that identify the
    /// browser are kept stable across calls, while the session-scoped
    /// `b_lsid` is regenerated.
    ///
    /// Anonymous sessions also fetch a `bili_ticket` (an HMAC-signed timestamp)
    /// and use the WBI keys returned with it. Failures are best-effort: the
    /// ticket only improves the risk-control score, so a network error does not
    /// make the whole bootstrap fail.
    ///
    /// # Errors
    ///
    /// Propagates HTTP/parse errors from the fingerprint endpoint, or
    /// [`BiliError::CookieBuild`] if the cookie store lock is poisoned.
    pub async fn bootstrap_buvid(&self) -> Result<(), BiliError> {
        self.ensure_buvid().await?;
        self.fill_device_cookies()?;
        if !self.is_logged_in() {
            let _ = self.refresh_ticket().await;
        }
        Ok(())
    }

    /// Fetch `buvid3`/`buvid4` from the fingerprint endpoint when absent.
    async fn ensure_buvid(&self) -> Result<(), BiliError> {
        let has_buvid3 = self
            .cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?
            .has("buvid3");
        if has_buvid3 {
            return Ok(());
        }

        let raw = self.get_raw(BUVID_SPI_URL, Params::new()).await?;
        let Some((buvid3, buvid4)) = parse_buvid(&raw) else {
            return Ok(());
        };
        let mut store = self
            .cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?;
        store.set_cookie("buvid3", buvid3);
        if let Some(buvid4) = buvid4 {
            store.set_cookie("buvid4", buvid4);
        }
        Ok(())
    }

    /// Fill in the browser-shaped device cookies the web client sends.
    fn fill_device_cookies(&self) -> Result<(), BiliError> {
        let now = device::now_secs();
        let values = [
            ("b_nut", now.to_string()),
            ("_uuid", device::uuid_infoc()),
            ("home_feed_column", "5".to_string()),
            (
                "browser_resolution",
                device::browser_resolution().to_string(),
            ),
            ("buvid_fp", device::buvid_fp()),
            ("LIVE_BUVID", device::live_buvid()),
            ("theme-tip-show", "SHOWED".to_string()),
            ("CURRENT_FNVAL", "4048".to_string()),
            ("sid", device::sid()),
            ("PVID", "1".to_string()),
            ("ogv_device_support_dolby", "0".to_string()),
            ("ogv_device_support_hdr", "0".to_string()),
        ];

        let mut store = self
            .cookie_store
            .lock()
            .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?;
        for (name, value) in values {
            if !store.has(name) {
                store.set_cookie(name, value);
            }
        }
        // The web client regenerates this one for every page load.
        store.set_cookie("b_lsid", device::b_lsid());
        Ok(())
    }

    /// Exchange a signed timestamp for `bili_ticket`.
    ///
    /// The response also carries the current WBI `img`/`sub` keys, so one
    /// request refreshes both.
    async fn refresh_ticket(&self) -> Result<(), BiliError> {
        let (has_ticket, expires) = {
            let store = self
                .cookie_store
                .lock()
                .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?;
            let expires = store
                .get("bili_ticket_expires")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            (store.has("bili_ticket"), expires)
        };
        let now = device::now_secs();
        if has_ticket && expires > now + 3600 {
            return Ok(());
        }

        let params = Params::new()
            .push("key_id", "ec02")
            .push("hexsign", device::ticket_hexsign(now))
            .push("context[ts]", now.to_string())
            .push("csrf", self.csrf().unwrap_or_default());
        let raw = self
            .post_query_raw(
                "https://api.bilibili.com/bapis/bilibili.api.ticket.v1.Ticket/GenWebTicket",
                params,
            )
            .await?;

        let Some(data) = raw.get("data") else {
            return Ok(());
        };
        let Some(ticket) = data.get("ticket").and_then(serde_json::Value::as_str) else {
            return Ok(());
        };
        let created_at = data
            .get("created_at")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(now);
        let ttl = data
            .get("ttl")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(259_200);
        {
            let mut store = self
                .cookie_store
                .lock()
                .map_err(|_| BiliError::CookieBuild("cookie store lock poisoned".into()))?;
            store.set_cookie("bili_ticket", ticket.to_string());
            store.set_cookie("bili_ticket_expires", (created_at + ttl).to_string());
        }

        if let (Some(img), Some(sub)) = (
            data.pointer("/nav/img").and_then(serde_json::Value::as_str),
            data.pointer("/nav/sub").and_then(serde_json::Value::as_str),
        ) && let Ok(cache) = WbiCache::with_ttl(img, sub, self.wbi_ttl)
        {
            *self.wbi_cache.write().await = Some(cache);
        }
        Ok(())
    }
}
