//! Cookie entry, scope matching and date/attribute helpers.

use std::time::{SystemTime, UNIX_EPOCH};

/// preserves what the server set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SameSite {
    Strict,
    Lax,
    None,
}

/// A single cookie with the attributes needed to decide whether it applies to
/// a request (`Domain` / `Path` / expiry / `Secure`).
#[derive(Clone, Debug)]
pub(crate) struct CookieEntry {
    pub(crate) name: String,
    pub(crate) value: String,
    /// Lower-case domain without a leading dot. `None` means a legacy/global
    /// cookie that is sent to every host.
    pub(crate) domain: Option<String>,
    pub(crate) path: Option<String>,
    /// Unix timestamp in seconds. `None` means a session cookie.
    pub(crate) expires: Option<i64>,
    /// `Domain` attribute was absent: only send to the exact host.
    pub(crate) host_only: bool,
    /// Only send over HTTPS.
    pub(crate) secure: bool,
    /// Server-set `SameSite` policy (informational; not part of the Cookie header).
    pub(crate) same_site: Option<SameSite>,
}

/// Identity of a stored cookie: name + scope.
///
/// RFC 6265 allows the same name to exist under different domains/paths, so
/// the name alone cannot be the map key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CookieKey {
    pub(crate) name: String,
    pub(crate) domain: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) host_only: bool,
}

impl CookieKey {
    pub(crate) fn from_entry(entry: &CookieEntry) -> Self {
        Self {
            name: entry.name.clone(),
            domain: entry.domain.clone(),
            path: entry.path.clone(),
            host_only: entry.host_only,
        }
    }
}

impl CookieEntry {
    pub(crate) fn is_expired(&self) -> bool {
        self.expires.is_some_and(|expires| expires <= now_unix())
    }

    pub(crate) fn matches(&self, host: &str, path: &str, is_https: bool) -> bool {
        if self.is_expired() {
            return false;
        }
        if self.secure && !is_https {
            return false;
        }
        let domain_ok = match &self.domain {
            None => true,
            Some(domain) if self.host_only => host.eq_ignore_ascii_case(domain),
            Some(domain) => {
                host.eq_ignore_ascii_case(domain)
                    || host
                        .to_ascii_lowercase()
                        .ends_with(&format!(".{}", domain.to_ascii_lowercase()))
            }
        };
        let path_ok = match self.path.as_deref() {
            None | Some("/") => true,
            Some(cookie_path) => {
                path == cookie_path || path.starts_with(&format!("{cookie_path}/"))
            }
        };
        domain_ok && path_ok
    }
}

pub(crate) fn host_matches_domain(host: &str, domain: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let domain = domain.to_ascii_lowercase();
    host == domain || host.ends_with(&format!(".{domain}"))
}

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

pub(crate) fn is_non_cookie_param(key: &str) -> bool {
    key.eq_ignore_ascii_case("Expires")
        || key.eq_ignore_ascii_case("gourl")
        || key.eq_ignore_ascii_case("domain")
        || key.eq_ignore_ascii_case("url")
        || key.eq_ignore_ascii_case("crossDomain")
}

/// Default cookie path (RFC 6265 5.1.4): the request path's directory.
pub(crate) fn default_cookie_path_for(request_path: &str) -> String {
    if !request_path.starts_with('/') {
        return "/".to_string();
    }
    match request_path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(index) => request_path[..index].to_string(),
    }
}

pub(crate) fn parse_same_site(raw: &str) -> Option<SameSite> {
    match raw.to_ascii_lowercase().as_str() {
        "strict" => Some(SameSite::Strict),
        "lax" => Some(SameSite::Lax),
        "none" => Some(SameSite::None),
        _ => None,
    }
}

/// Parse an RFC 1123 HTTP date (`Sun, 06 Nov 1994 08:49:37 GMT`).
pub(crate) fn parse_http_date(raw: &str) -> Option<i64> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    let day: i64 = parts.get(1)?.trim_end_matches(',').parse().ok()?;
    let month = match parts.get(2)?.to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    let year: i64 = parts.get(3)?.parse().ok()?;
    let mut time = parts.get(4)?.split(':');
    let hour: i64 = time.next()?.parse().ok()?;
    let minute: i64 = time.next()?.parse().ok()?;
    let second: i64 = time.next()?.parse().ok()?;
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
