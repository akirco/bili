//! Device fingerprint values shared by the web API requests.
//!
//! The Bilibili web client sends a handful of browser-shaped values on every
//! request: the four `dm_img_*` parameters (mouse/WebGL samples) that take part
//! in WBI signing, the installer-scoped device cookies (`_uuid`, `buvid_fp`, …)
//! and the `bili_ticket` HMAC. They are not derived from the account, so a
//! single set can be reused for the lifetime of the cookie jar.

use crate::client::Params;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

/// WebGL strings reported by a Windows Chrome profile. They only need to look
/// plausible; the server does not verify they match the TLS fingerprint.
const WEBGL_VERSION: &str = "WebGL 1.0 (OpenGL ES 2.0 Chromium)";
const WEBGL_RENDERER: &str =
    "ANGLE (NVIDIA, NVIDIA GeForce RTX 5060 Ti (0x00002D04) Direct3D11 vs_5_0 ps_5_0, D3D11)";
const WEBGL_VENDOR: &str = "Google Inc. (NVIDIA)";
const BROWSER_RESOLUTION: &str = "2560-1215";

/// `bili_ticket` HMAC key, fixed by the web client.
const TICKET_KEY: &[u8] = b"XgwSnGZ1p";

/// Build the four `dm_img_*` parameters.
///
/// They must be appended **before** WBI signing; Bilibili rejects space and
/// player requests that are signed without them with `-352`.
pub(crate) fn dm_img_params() -> Params {
    let cover = cover_img_str();

    let offset = rand::random_range(1..=350_i64);
    let width = rand::random_range(7500..7900_i64);
    let height = rand::random_range(9000..9200_i64);
    let depth = rand::random_range(0..120_i64);
    let inter = format!(
        r#"{{"ds":[],"wh":[{width},{height},{depth}],"of":[{offset},{},{offset}]}}"#,
        offset * 2
    );

    Params::new()
        .push("dm_img_list", "[]")
        .push("dm_img_str", b64_no_pad(WEBGL_VERSION))
        .push("dm_cover_img_str", b64_no_pad(&cover))
        .push("dm_img_inter", inter)
}

/// The renderer + vendor pair, with the last character dropped, matching the
/// web client's `dm_cover_img_str`.
fn cover_img_str() -> String {
    let mut cover = String::from(WEBGL_RENDERER);
    cover.push_str(WEBGL_VENDOR);
    cover.pop();
    cover
}

/// `encodeURIComponent`-style base64 without padding, as used by `dm_img_str`.
fn b64_no_pad(value: &str) -> String {
    STANDARD_NO_PAD.encode(value.as_bytes())
}

/// Current Unix time in seconds.
pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Current Unix time in milliseconds.
pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Lower/upper-case random hex string.
pub(crate) fn random_hex(len: usize, upper: bool) -> String {
    let alphabet = if upper {
        b"0123456789ABCDEF"
    } else {
        b"0123456789abcdef"
    };
    (0..len)
        .map(|_| alphabet[rand::random_range(0..16)] as char)
        .collect()
}

fn random_from(alphabet: &[u8], len: usize) -> String {
    (0..len)
        .map(|_| alphabet[rand::random_range(0..alphabet.len())] as char)
        .collect()
}

/// `_uuid`: five random blocks, the millisecond tail and the `infoc` marker.
pub(crate) fn uuid_infoc() -> String {
    const HEX: &[u8] = b"123456789ABCDEF0";
    let mut out = String::with_capacity(46);
    for (index, len) in [8, 4, 4, 4, 12].into_iter().enumerate() {
        if index > 0 {
            out.push('-');
        }
        out.push_str(&random_from(HEX, len));
    }
    let _ = write!(out, "{:05}", now_millis() % 100_000);
    out.push_str("infoc");
    out
}

/// `b_lsid`: 8 random hex digits, `_`, then the millisecond timestamp in hex.
pub(crate) fn b_lsid() -> String {
    format!("{}_{}", random_hex(8, true), uppercase_hex(now_millis()))
}

/// Session id: eight lowercase alphanumeric characters.
pub(crate) fn sid() -> String {
    random_from(b"0123456789abcdefghijklmnopqrstuvwxyz", 8)
}

/// (`LIVE_BUVID`): `AUTO` + seconds + nine random digits.
pub(crate) fn live_buvid() -> String {
    format!("AUTO{}{}", now_secs(), random_from(b"0123456789", 9))
}

/// Installer-scoped device fingerprint. The web client derives it from a
/// canvas/WebGL fingerprint; any stable 32-hex value is accepted, so generate
/// one once and persist it in the cookie jar.
pub(crate) fn buvid_fp() -> String {
    random_hex(32, false)
}

/// Resolution cookie (`browser_resolution`).
pub(crate) fn browser_resolution() -> &'static str {
    BROWSER_RESOLUTION
}

/// `bili_ticket` hex signature over `ts{timestamp}`.
pub(crate) fn ticket_hexsign(ts: u64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(TICKET_KEY).expect("HMAC accepts any key length");
    mac.update(format!("ts{ts}").as_bytes());
    let mut signature = String::with_capacity(64);
    for byte in mac.finalize().into_bytes() {
        let _ = write!(signature, "{byte:02x}");
    }
    signature
}

fn uppercase_hex(value: u64) -> String {
    format!("{value:X}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn dm_img_base64_matches_reference_profile() {
        assert_eq!(
            b64_no_pad(WEBGL_VERSION),
            "V2ViR0wgMS4wIChPcGVuR0wgRVMgMi4wIENocm9taXVtKQ"
        );
    }

    #[test]
    fn dm_cover_base64_matches_reference_profile() {
        assert_eq!(
            b64_no_pad(&cover_img_str()),
            "QU5HTEUgKE5WSURJQSwgTlZJRElBIEdlRm9yY2UgUlRYIDUwNjAgVGkgKDB4MDAwMDJEMDQpIERpcmVjdDNEMTEgdnNfNV8wIHBzXzVfMCwgRDNEMTEpR29vZ2xlIEluYy4gKE5WSURJQQ"
        );
    }

    #[test]
    fn dm_img_params_have_all_four_fields() {
        let params = dm_img_params();
        let items: Vec<_> = params.iter().collect();
        let keys: HashSet<_> = items.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            keys,
            HashSet::from([
                "dm_img_list",
                "dm_img_str",
                "dm_cover_img_str",
                "dm_img_inter"
            ])
        );
        let inter = items.iter().find(|(k, _)| *k == "dm_img_inter").unwrap().1;
        assert!(inter.starts_with(r#"{"ds":[],"wh":["#));
    }

    #[test]
    fn uuid_has_expected_shape() {
        let uuid = uuid_infoc();
        assert_eq!(uuid.len(), 8 + 1 + 4 + 1 + 4 + 1 + 4 + 1 + 12 + 5 + 5);
        assert!(uuid.ends_with("infoc"));
        assert_eq!(uuid.matches('-').count(), 4);
    }

    #[test]
    fn random_hex_respects_case_and_length() {
        assert_eq!(random_hex(16, true).len(), 16);
        assert!(random_hex(16, true).chars().all(|c| c.is_ascii_hexdigit()));
        assert!(
            random_hex(16, false)
                .chars()
                .all(|c| !c.is_ascii_uppercase())
        );
    }

    #[test]
    fn ticket_signature_is_stable() {
        let signature = ticket_hexsign(1_700_000_000);
        assert_eq!(signature.len(), 64);
        assert!(signature.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(signature, ticket_hexsign(1_700_000_000));
        // openssl dgst -sha256 -hmac 'XgwSnGZ1p' over "ts1700000000"
        assert_eq!(
            signature,
            "bb79f0d980ffbb51597aa1a3e8b55603025cc1322ac766f4c1a98852e6182514"
        );
    }
}
