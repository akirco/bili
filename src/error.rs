use thiserror::Error;

/// Bilibili API client error type
///
/// Wraps HTTP, JSON parsing, API response, and other errors. Marked
/// `non_exhaustive` so new variants can be added without a breaking release.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum BiliError {
    /// HTTP request error
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    /// JSON serialization/deserialization error
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Bilibili API returned error
    ///
    /// Contains error code and error message
    #[error("API error {code}: {message}")]
    Api { code: i64, message: String },

    /// CSRF token not found
    #[error("CSRF token not found")]
    CsrfNotFound,

    /// Bilibili risk control / rate limiting (HTTP 412 or 429)
    #[error(
        "Bilibili rate limited or risk-controlled (HTTP 412/429); retry later or supply a full cookie (including buvid3)"
    )]
    RateLimited,

    /// Parse error
    #[error("Parse error: {0}")]
    Parse(String),

    /// Requested page does not exist in a multi-part video.
    #[error("no such page: P{0}")]
    NoSuchPage(i64),

    /// Retry loop ended without a success or a classified error.
    #[error("request failed after {attempts} attempt(s)")]
    RetryExhausted { attempts: u32 },

    /// Cookie header build failed
    #[error("Cookie header build failed: {0}")]
    CookieBuild(String),

    /// API returned null data field
    #[error("API response data is null for {endpoint}")]
    NullData { endpoint: String },
}
