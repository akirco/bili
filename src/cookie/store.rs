//! `CookieStore`: in-memory jar, request scoping, and disk flushing.

use super::entry::{
    CookieEntry, CookieKey, default_cookie_path_for, host_matches_domain, is_non_cookie_param,
    now_unix, parse_http_date, parse_same_site,
};
use super::persist::{CookieCollection, Persisted, persist_to_disk};
use reqwest::header::HeaderValue;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const SAVE_INTERVAL: Duration = Duration::from_secs(10);

/// Bilibili cookie store — persists auth cookies to disk,
/// auto-exports Set-Cookie from responses.
pub struct CookieStore {
    /// Read from disk on first use: building a client must not touch the
    /// cookie file, so an app that never needs an account never opens it.
    cookies: OnceLock<HashMap<CookieKey, CookieEntry>>,
    path: PathBuf,
    last_save: Instant,
    dirty: bool,
}

impl CookieStore {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            cookies: OnceLock::new(),
            path,
            last_save: Instant::now(),
            dirty: false,
        }
    }

    /// The cookie jar, loaded from disk the first time it is asked for.
    pub(super) fn map(&self) -> &HashMap<CookieKey, CookieEntry> {
        self.cookies.get_or_init(|| load_from_disk(&self.path))
    }

    fn map_mut(&mut self) -> &mut HashMap<CookieKey, CookieEntry> {
        let path = self.path.clone();
        self.cookies.get_or_init(|| load_from_disk(&path));
        self.cookies
            .get_mut()
            .expect("the cookie map is initialized just above")
    }
}

/// Read the persisted cookie jar, dropping the entries that already expired.
fn load_from_disk(path: &Path) -> HashMap<CookieKey, CookieEntry> {
    let persisted = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Persisted>(&s).ok())
        .unwrap_or_default();

    let mut cookies: HashMap<CookieKey, CookieEntry> = HashMap::new();
    match persisted.cookies {
        CookieCollection::Legacy(map) => {
            for (name, cookie) in map {
                let entry = cookie.into_entry(name);
                cookies.insert(CookieKey::from_entry(&entry), entry);
            }
        }
        CookieCollection::List(list) => {
            for persisted in list {
                let entry: CookieEntry = persisted.into();
                cookies.insert(CookieKey::from_entry(&entry), entry);
            }
        }
    }
    cookies.retain(|_, cookie| !cookie.is_expired());
    cookies
}

impl CookieStore {

    /// Whether the user is logged in (has a non-expired SESSDATA cookie).
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        self.get("SESSDATA").is_some()
    }

    /// Check if a non-expired cookie key exists.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Get a non-expired cookie value by name.
    ///
    /// If the same name exists under several scopes, an arbitrary non-expired
    /// one is returned; use [`Self::build_cookie_header_for`] for request
    /// scoping.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.map()
            .values()
            .find(|cookie| cookie.name == key && !cookie.is_expired())
            .map(|cookie| cookie.value.as_str())
    }

    /// Set a cookie bootstrapped at runtime (e.g. `buvid3`).
    pub(crate) fn set_cookie(&mut self, name: &str, value: String) {
        let changed = self.insert(CookieEntry {
            name: name.to_string(),
            value,
            domain: Some("bilibili.com".to_string()),
            path: Some("/".to_string()),
            expires: None,
            host_only: false,
            secure: false,
            same_site: None,
        });
        if changed {
            self.dirty = true;
        }
    }

    /// CSRF token (from `bili_jct` cookie).
    #[must_use]
    pub fn csrf_token(&self) -> &str {
        self.map()
            .values()
            .find(|cookie| cookie.name == "bili_jct" && !cookie.is_expired())
            .map_or("", |cookie| cookie.value.as_str())
    }

    /// Build Cookie header value for requests, ignoring any host/path scope.
    ///
    /// This is mainly for diagnostics and tests. Request code should use
    /// [`Self::build_cookie_header_for`] so cookies are scoped to the URL.
    /// Entries are ordered by path length (most specific first, per RFC 6265)
    /// then by name, so the header is stable across calls. Expired cookies are
    /// excluded.
    #[must_use]
    pub fn build_cookie_header(&self) -> Option<HeaderValue> {
        self.header_from(|_| true)
    }

    /// Build the Cookie header for a specific request URL, honoring
    /// `Domain` / `Path` / expiry.
    #[must_use]
    pub fn build_cookie_header_for(&self, url: &reqwest::Url) -> Option<HeaderValue> {
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let path = url.path();
        let is_https = url.scheme() == "https";
        self.header_from(|cookie| cookie.matches(&host, path, is_https))
    }

    fn header_from<F>(&self, include: F) -> Option<HeaderValue>
    where
        F: Fn(&CookieEntry) -> bool,
    {
        let mut entries: Vec<(&str, &str, usize)> = self
            .map()
            .values()
            .filter(|cookie| !cookie.is_expired() && include(cookie))
            .map(|cookie| {
                let path_len = cookie.path.as_deref().unwrap_or("/").len();
                (cookie.name.as_str(), cookie.value.as_str(), path_len)
            })
            .collect();
        if entries.is_empty() {
            return None;
        }
        entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
        let parts: Vec<String> = entries
            .into_iter()
            .map(|(name, value, _)| format!("{name}={value}"))
            .collect();
        HeaderValue::from_str(&parts.join("; ")).ok()
    }

    /// Get SESSDATA value.
    #[must_use]
    pub fn get_sessdata(&self) -> Option<&str> {
        self.get("SESSDATA")
    }

    /// Parse cookies from a URL's query parameters (used by the QR login flow).
    pub fn set_from_url(&mut self, url: &reqwest::Url) {
        let expires = url
            .query_pairs()
            .find(|(key, _)| key.eq_ignore_ascii_case("Expires"))
            .and_then(|(_, value)| value.parse::<i64>().ok());
        self.set_cookies(
            url.query_pairs()
                .filter(|(key, _)| !is_non_cookie_param(key))
                .map(|(k, v)| (k.into_owned(), v.into_owned())),
            Some("bilibili.com"),
            expires,
            url.scheme() == "https",
        );
    }

    /// Parse a raw `Cookie` header string (`SESSDATA=x; bili_jct=y; DedeUserID=1`).
    ///
    /// Every `name=value` pair is stored; a cookie jar should not second-guess
    /// which cookies the site needs (risk-control cookies beyond the well-known
    /// auth ones are common).
    pub fn set_from_cookie_string(&mut self, cookies: &str) {
        self.set_cookies(
            cookies.split(';').filter_map(|part| {
                let (k, v) = part.trim().split_once('=')?;
                let name = k.trim();
                (!name.is_empty()).then(|| (name.to_string(), v.trim().to_string()))
            }),
            Some("bilibili.com"),
            None,
            false,
        );
    }

    fn set_cookies<I>(
        &mut self,
        cookies: I,
        domain: Option<&str>,
        expires: Option<i64>,
        secure: bool,
    ) where
        I: Iterator<Item = (String, String)>,
    {
        let mut changed = false;
        for (name, value) in cookies {
            let entry = CookieEntry {
                name,
                value,
                domain: domain.map(str::to_string),
                path: Some("/".to_string()),
                expires,
                host_only: false,
                secure,
                same_site: None,
            };
            changed |= self.insert(entry);
        }
        if changed {
            self.dirty = true;
            self.flush_if_stale();
        }
    }

    fn insert(&mut self, entry: CookieEntry) -> bool {
        let key = CookieKey::from_entry(&entry);
        let map = self.map_mut();
        let unchanged = map.get(&key).is_some_and(|existing| {
            existing.value == entry.value
                && existing.domain == entry.domain
                && existing.path == entry.path
                && existing.expires == entry.expires
                && existing.host_only == entry.host_only
                && existing.secure == entry.secure
                && existing.same_site == entry.same_site
        });
        if unchanged {
            return false;
        }
        map.insert(key, entry);
        true
    }

    /// Remove the cookie identified by name + Domain + Path.
    ///
    /// Returns whether anything was removed. A cookie whose `Domain` is unknown
    /// (`None`, a legacy/global entry) matches any requested domain.
    fn remove_matching(&mut self, name: &str, domain: Option<&str>, path: &str) -> bool {
        let map = self.map_mut();
        let key = map
            .iter()
            .find(|(_, entry)| {
                let domain_matches = entry.domain.is_none()
                    || match (&entry.domain, domain) {
                        (Some(stored), Some(target)) => stored.eq_ignore_ascii_case(target),
                        _ => false,
                    };
                entry.name == name && domain_matches && entry.path.as_deref().unwrap_or("/") == path
            })
            .map(|(key, _)| key.clone());
        match key {
            Some(key) => {
                map.remove(&key);
                true
            }
            None => false,
        }
    }

    /// Extract Set-Cookie from response headers and update internal state.
    pub fn update_from_response(
        &mut self,
        url: &reqwest::Url,
        headers: &reqwest::header::HeaderMap,
    ) {
        let default_domain = url.host_str().map(str::to_ascii_lowercase);
        let default_path = default_cookie_path_for(url.path());
        let mut changed = false;

        for set_cookie in &headers.get_all("set-cookie") {
            let Ok(value) = set_cookie.to_str() else {
                continue;
            };
            let mut parts = value.split(';');
            let Some(cookie_part) = parts.next() else {
                continue;
            };
            let Some((name, raw_value)) = cookie_part.split_once('=') else {
                continue;
            };
            let name = name.trim().to_string();
            let value = raw_value.trim().to_string();

            let mut domain = None;
            let mut path = default_path.clone();
            let mut max_age = None;
            let mut expires = None;
            let mut secure = false;
            let mut same_site = None;
            for attribute in parts {
                let attribute = attribute.trim();
                if attribute.eq_ignore_ascii_case("secure") {
                    secure = true;
                    continue;
                }
                let Some((key, raw)) = attribute.split_once('=') else {
                    continue; // HttpOnly / other flags
                };
                match key.trim().to_ascii_lowercase().as_str() {
                    "domain" => {
                        domain = Some(raw.trim().trim_start_matches('.').to_ascii_lowercase());
                    }
                    "path" => path = raw.trim().to_string(),
                    "max-age" => max_age = raw.trim().parse::<i64>().ok(),
                    "expires" => expires = parse_http_date(raw.trim()),
                    "samesite" => same_site = parse_same_site(raw.trim()),
                    _ => {}
                }
            }

            let expires = max_age
                .map(|seconds| {
                    if seconds <= 0 {
                        0
                    } else {
                        now_unix().saturating_add(seconds)
                    }
                })
                .or(expires);

            // A response may only set cookies for the host it came from (or a
            // parent domain). Reject `Domain=` values that do not domain-match
            // the request URL so a bilibili response cannot plant cookies for
            // unrelated hosts.
            if let Some(requested) = &domain {
                let Some(host) = default_domain.as_deref() else {
                    continue;
                };
                if !host_matches_domain(host, requested) {
                    continue;
                }
            }

            let deletion_domain = domain.clone().or_else(|| default_domain.clone());
            let should_delete = value.is_empty() || expires.is_some_and(|e| e <= now_unix());
            if should_delete {
                // Delete only the cookie that matches the Domain/Path the
                // server is addressing; never wipe a same-name cookie from
                // another host or path.
                changed |= self.remove_matching(&name, deletion_domain.as_deref(), &path);
                continue;
            }

            let host_only = domain.is_none();
            let entry = CookieEntry {
                name,
                value,
                domain: domain.or(default_domain.clone()),
                path: Some(path),
                expires,
                host_only,
                secure,
                same_site,
            };
            changed |= self.insert(entry);
        }

        if changed {
            self.dirty = true;
            self.flush_if_stale();
        }
    }

    /// Force flush cookies to disk.
    ///
    /// Uses blocking `std::fs` I/O while holding the cookie-store mutex. It is
    /// meant for the end of a short-lived CLI process, not for hot async paths;
    /// callers inside a Tokio runtime should treat it as a blocking call.
    ///
    /// Writes to a temporary file and renames it into place so a crash cannot
    /// leave a half-written cookie jar. On Unix the file is created with mode
    /// `0600` from the start.
    pub fn flush(&mut self) {
        let path = self.path.clone();
        let cookies = self.map_mut();
        cookies.retain(|_, cookie| !cookie.is_expired());
        if persist_to_disk(&path, cookies).is_ok() {
            self.dirty = false;
            self.last_save = Instant::now();
        }
    }

    fn flush_if_stale(&mut self) {
        if self.dirty && self.last_save.elapsed() >= SAVE_INTERVAL {
            self.flush();
        }
    }
}

impl Drop for CookieStore {
    fn drop(&mut self) {
        // Only touch the disk if something actually changed: constructing a
        // client for a read-only command must not rewrite the cookie jar.
        if self.dirty {
            self.flush();
        }
    }
}

/// Shared cookie store type.
pub type SharedCookieStore = Arc<Mutex<CookieStore>>;

/// Create a new shared cookie store.
#[must_use]
pub fn new_shared(path: PathBuf) -> SharedCookieStore {
    Arc::new(Mutex::new(CookieStore::new(path)))
}

/// Default cookie path: ~/.config/bili/cookies.json
pub fn default_cookie_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".config").join("bili").join("cookies.json")
}
