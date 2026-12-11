//! Bilibili cookie jar: RFC 6265-style scope matching, persistence, and the
//! shared `CookieStore` type used by the HTTP transport.

mod entry;
mod persist;
mod store;

#[allow(unused_imports)]
pub(crate) use entry::*;
#[allow(unused_imports)]
pub(crate) use persist::*;
pub use store::{CookieStore, SharedCookieStore, default_cookie_path, new_shared};

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_cookie_path() -> PathBuf {
        let dir = std::env::temp_dir().join("bili_cookie_test");
        let _ = std::fs::create_dir_all(&dir);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        dir.join(format!("test_{ts}.json"))
    }

    fn header_for(store: &CookieStore, url: &str) -> Option<String> {
        store
            .build_cookie_header_for(&reqwest::Url::parse(url).unwrap())
            .map(|header| header.to_str().unwrap().to_string())
    }

    fn persisted_names(persisted: &Persisted) -> Vec<&str> {
        match &persisted.cookies {
            CookieCollection::Legacy(map) => map.keys().map(String::as_str).collect(),
            CookieCollection::List(list) => list.iter().map(|entry| entry.name.as_str()).collect(),
        }
    }

    fn persisted_value<'a>(persisted: &'a Persisted, name: &str) -> Option<&'a str> {
        match &persisted.cookies {
            CookieCollection::Legacy(map) => map.get(name).map(|cookie| match cookie {
                PersistedCookie::Legacy(value) | PersistedCookie::Full { value, .. } => {
                    value.as_str()
                }
            }),
            CookieCollection::List(list) => list
                .iter()
                .find(|entry| entry.name == name)
                .map(|entry| entry.value.as_str()),
        }
    }

    #[test]
    fn new_store_creates_empty() {
        let path = temp_cookie_path();
        let store = CookieStore::new(path.clone());
        assert!(!store.is_logged_in());
        assert_eq!(store.csrf_token(), "");
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn new_store_loads_legacy_format() {
        let path = temp_cookie_path();
        std::fs::write(
            &path,
            r#"{"cookies":{"SESSDATA":"test_token","bili_jct":"csrf123"}}"#,
        )
        .unwrap();

        let store = CookieStore::new(path.clone());
        assert!(store.is_logged_in());
        assert_eq!(store.csrf_token(), "csrf123");
        assert_eq!(store.get_sessdata(), Some("test_token"));
        assert!(header_for(&store, "https://api.bilibili.com/x").is_some());
        assert_eq!(header_for(&store, "https://example.com/x"), None);
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn unchanged_store_does_not_rewrite_the_file() {
        let path = temp_cookie_path();
        std::fs::write(&path, "sentinel").unwrap();
        let store = CookieStore::new(path.clone());
        drop(store);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "sentinel");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn flush_persists_cookies() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        store.set_cookie("key", "value".to_string());
        store.flush();

        let content = std::fs::read_to_string(&path).unwrap();
        let loaded: Persisted = serde_json::from_str(&content).unwrap();
        assert_eq!(persisted_value(&loaded, "key"), Some("value"));
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn flush_writes_atomically_with_owner_only_permissions() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        store.set_from_cookie_string("SESSDATA=token; bili_jct=csrf");
        store.flush();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // No temporary file for *this* cookie jar is left behind (other tests
        // in the same directory may have their own in-flight temp files).
        let dir = path.parent().unwrap();
        let file_name = path.file_name().unwrap().to_string_lossy();
        let tmp_prefix = format!(".{file_name}.");
        let has_tmp = std::fs::read_dir(dir).unwrap().any(|entry| {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            let is_tmp = std::path::Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"));
            name.starts_with(&tmp_prefix) && is_tmp
        });
        assert!(!has_tmp, "temporary cookie file was not renamed");

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn build_cookie_header_contains_cookies() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        store.set_from_cookie_string("SESSDATA=abc; bili_jct=xyz");
        let header = store.build_cookie_header().unwrap();
        let val = header.to_str().unwrap();
        assert!(val.contains("SESSDATA=abc"));
        assert!(val.contains("bili_jct=xyz"));
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn build_cookie_header_empty_returns_none() {
        let path = temp_cookie_path();
        let store = CookieStore::new(path.clone());
        assert!(store.build_cookie_header().is_none());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn set_from_url_parses_sessdata() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse(
            "https://bilibili.com/?SESSDATA=test123&bili_jct=csrf456&DedeUserID=789",
        )
        .unwrap();
        store.set_from_url(&url);
        assert!(store.is_logged_in());
        assert_eq!(store.csrf_token(), "csrf456");
        assert_eq!(store.get_sessdata(), Some("test123"));
        drop(store);

        // Mutations are persisted on drop even if the 10s throttle has not elapsed.
        let loaded: Persisted =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(persisted_names(&loaded).contains(&"SESSDATA"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn cookies_are_scoped_by_domain_and_path() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());

        let url = reqwest::Url::parse("https://api.bilibili.com/x/player").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=domain-cookie; Domain=.bilibili.com; Path=/x"),
        );
        headers.append(
            "set-cookie",
            HeaderValue::from_static("buvid3=host-cookie; Path=/"),
        );
        store.update_from_response(&url, &headers);

        assert_eq!(
            header_for(&store, "https://api.bilibili.com/x/player").as_deref(),
            Some("SESSDATA=domain-cookie; buvid3=host-cookie")
        );
        assert_eq!(
            header_for(&store, "https://www.bilibili.com/x/player").as_deref(),
            Some("SESSDATA=domain-cookie")
        );
        assert_eq!(
            header_for(&store, "https://api.bilibili.com/other").as_deref(),
            Some("buvid3=host-cookie")
        );
        assert_eq!(
            header_for(&store, "https://www.bilibili.com/xyz").as_deref(),
            None
        );
        assert_eq!(
            header_for(&store, "https://example.com/x/player").as_deref(),
            None
        );

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn expired_cookies_are_ignored_and_pruned() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse("https://api.bilibili.com/x").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=gone; Max-Age=0; Path=/"),
        );
        store.update_from_response(&url, &headers);
        assert!(!store.is_logged_in());

        headers.clear();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=old; Expires=Sun, 06 Nov 1994 08:49:37 GMT; Path=/"),
        );
        store.update_from_response(&url, &headers);
        assert!(!store.is_logged_in());

        store.flush();
        let loaded: Persisted =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(!persisted_names(&loaded).contains(&"SESSDATA"));

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn secure_cookies_require_https_and_same_site_is_kept() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse("https://api.bilibili.com/x").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            "set-cookie",
            HeaderValue::from_static(
                "SESSDATA=secret; Domain=.bilibili.com; Path=/; Secure; SameSite=Lax",
            ),
        );
        store.update_from_response(&url, &headers);

        assert_eq!(header_for(&store, "http://api.bilibili.com/x"), None);
        assert_eq!(
            header_for(&store, "https://api.bilibili.com/x").as_deref(),
            Some("SESSDATA=secret")
        );
        let entry = store
            .cookies
            .values()
            .find(|cookie| cookie.name == "SESSDATA")
            .unwrap();
        assert!(entry.secure);
        assert_eq!(entry.same_site, Some(SameSite::Lax));

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn deletion_matches_domain_and_path() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse("https://api.bilibili.com/x").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=keep; Domain=.bilibili.com; Path=/x"),
        );
        store.update_from_response(&url, &headers);

        headers.clear();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=; Domain=.bilibili.com; Path=/"),
        );
        store.update_from_response(&url, &headers);
        assert_eq!(
            store.get_sessdata(),
            Some("keep"),
            "wrong path must not delete"
        );

        headers.clear();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=; Domain=example.com; Path=/x"),
        );
        store.update_from_response(&url, &headers);
        assert_eq!(
            store.get_sessdata(),
            Some("keep"),
            "wrong domain must not delete"
        );

        headers.clear();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("SESSDATA=; Domain=.bilibili.com; Path=/x"),
        );
        store.update_from_response(&url, &headers);
        assert_eq!(store.get_sessdata(), None);

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn set_cookie_with_foreign_domain_is_rejected() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse("https://api.bilibili.com/x").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append(
            "set-cookie",
            HeaderValue::from_static("tracker=1; Domain=example.com; Path=/"),
        );
        headers.append(
            "set-cookie",
            HeaderValue::from_static("ok=1; Domain=.bilibili.com; Path=/"),
        );
        store.update_from_response(&url, &headers);

        assert!(
            header_for(&store, "https://example.com/").is_none(),
            "a bilibili response must not set cookies for another host"
        );
        assert_eq!(
            header_for(&store, "https://api.bilibili.com/").as_deref(),
            Some("ok=1")
        );

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn same_name_different_scope_coexists() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse("https://api.bilibili.com/x/player").unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.append("set-cookie", HeaderValue::from_static("name=root; Path=/"));
        headers.append(
            "set-cookie",
            HeaderValue::from_static("name=nested; Path=/x"),
        );
        store.update_from_response(&url, &headers);

        assert_eq!(
            header_for(&store, "https://api.bilibili.com/x/player").as_deref(),
            Some("name=nested; name=root"),
            "the more specific path sorts first and both survive"
        );
        assert_eq!(
            header_for(&store, "https://api.bilibili.com/other").as_deref(),
            Some("name=root")
        );

        store.flush();
        let loaded: Persisted =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let names = persisted_names(&loaded);
        assert_eq!(names.iter().filter(|name| **name == "name").count(), 2);

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn cookie_string_keeps_all_cookies_not_just_auth_ones() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        store.set_from_cookie_string("SESSDATA=a; DedeUserID__ckMd5=b; sid=c; noequal");
        let names: Vec<&str> = store.cookies.values().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"SESSDATA"));
        assert!(names.contains(&"DedeUserID__ckMd5"));
        assert!(names.contains(&"sid"));
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn url_login_ignores_non_cookie_params() {
        let path = temp_cookie_path();
        let mut store = CookieStore::new(path.clone());
        let url = reqwest::Url::parse(
            "https://passport.bilibili.com/crossDomain?SESSDATA=a&gourl=https%3A%2F%2Fwww.bilibili.com&Expires=1",
        )
        .unwrap();
        store.set_from_url(&url);
        let names: Vec<&str> = store.cookies.values().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["SESSDATA"]);
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn default_cookie_path_uses_request_directory() {
        assert_eq!(default_cookie_path_for("/"), "/");
        assert_eq!(default_cookie_path_for("/x"), "/");
        assert_eq!(default_cookie_path_for("/x/player"), "/x");
        assert_eq!(default_cookie_path_for("/x/player/wbi"), "/x/player");
    }

    #[test]
    fn parse_http_date_matches_known_timestamp() {
        assert_eq!(
            parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(784_111_777)
        );
        assert_eq!(parse_http_date("not a date"), None);
    }

    #[test]
    fn days_from_civil_epoch() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }
}
