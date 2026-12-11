//! On-disk cookie format and atomic persistence.

use super::entry::{CookieEntry, CookieKey, SameSite};
use std::collections::HashMap;

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct Persisted {
    #[serde(default)]
    pub(crate) cookies: CookieCollection,
}

/// Old files stored a `{name: cookie}` map; new files store a list so the same
/// name can appear under multiple domains/paths.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum CookieCollection {
    Legacy(HashMap<String, PersistedCookie>),
    List(Vec<PersistedEntry>),
}

impl Default for CookieCollection {
    fn default() -> Self {
        Self::List(Vec::new())
    }
}

/// Accept both the old `{"name": "value"}` format and the
/// `{"name": {"value": ...}}` format. The name comes from the map key.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum PersistedCookie {
    Legacy(String),
    Full {
        value: String,
        #[serde(default)]
        domain: Option<String>,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        expires: Option<i64>,
        #[serde(default)]
        host_only: bool,
        #[serde(default)]
        secure: bool,
        #[serde(default)]
        same_site: Option<SameSite>,
    },
}

/// One cookie in the new on-disk format, carrying its own name and scope.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct PersistedEntry {
    pub(crate) name: String,
    pub(crate) value: String,
    #[serde(default)]
    pub(crate) domain: Option<String>,
    #[serde(default)]
    pub(crate) path: Option<String>,
    #[serde(default)]
    pub(crate) expires: Option<i64>,
    #[serde(default)]
    pub(crate) host_only: bool,
    #[serde(default)]
    pub(crate) secure: bool,
    #[serde(default)]
    pub(crate) same_site: Option<SameSite>,
}

impl PersistedCookie {
    pub(crate) fn into_entry(self, name: String) -> CookieEntry {
        match self {
            Self::Legacy(value) => CookieEntry {
                name,
                value,
                domain: Some("bilibili.com".to_string()),
                path: Some("/".to_string()),
                expires: None,
                host_only: false,
                secure: false,
                same_site: None,
            },
            Self::Full {
                value,
                domain,
                path,
                expires,
                host_only,
                secure,
                same_site,
            } => CookieEntry {
                name,
                value,
                domain,
                path,
                expires,
                host_only,
                secure,
                same_site,
            },
        }
    }
}

impl From<&CookieEntry> for PersistedEntry {
    fn from(entry: &CookieEntry) -> Self {
        Self {
            name: entry.name.clone(),
            value: entry.value.clone(),
            domain: entry.domain.clone(),
            path: entry.path.clone(),
            expires: entry.expires,
            host_only: entry.host_only,
            secure: entry.secure,
            same_site: entry.same_site,
        }
    }
}

impl From<PersistedEntry> for CookieEntry {
    fn from(entry: PersistedEntry) -> Self {
        Self {
            name: entry.name,
            value: entry.value,
            domain: entry.domain,
            path: entry.path,
            expires: entry.expires,
            host_only: entry.host_only,
            secure: entry.secure,
            same_site: entry.same_site,
        }
    }
}

pub(crate) fn persist_to_disk(
    path: &std::path::Path,
    cookies: &HashMap<CookieKey, CookieEntry>,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let persisted = Persisted {
        cookies: CookieCollection::List(cookies.values().map(PersistedEntry::from).collect()),
    };
    let json = serde_json::to_string_pretty(&persisted).map_err(std::io::Error::other)?;

    // Write to a sibling temp file and rename: a crash/kill leaves either the
    // old jar or the new one, never a truncated JSON file.
    let file_name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("cookies.json");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    write_private(&tmp, json.as_bytes())?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Write `data` with owner-only permissions from the moment the file exists.
pub(crate) fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        // `mode` only applies on creation; make sure a stale temp file from a
        // previous crash is also tightened.
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(data)?;
        file.sync_all()
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data)
    }
}
