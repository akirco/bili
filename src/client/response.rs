//! The JSON envelope every Bilibili API endpoint returns.

use crate::error::BiliError;

/// Standard Bilibili response envelope:
/// `{"code": 0, "message": "0", "ttl": 1, "data": ...}`.
///
/// `non_exhaustive` so optional envelope fields can be added later without
/// breaking callers.
#[non_exhaustive]
#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct BiliResponse<T> {
    pub code: i64,
    #[serde(default)]
    pub message: String,
    pub ttl: Option<i64>,
    pub data: Option<T>,
}

impl<T> BiliResponse<T> {
    /// Return `Ok(())` when the API reported success (`code == 0`),
    /// otherwise an [`BiliError::Api`].
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::Api`] if `code` is non-zero.
    pub fn ensure_ok(&self) -> Result<(), BiliError> {
        if self.code == 0 {
            Ok(())
        } else {
            Err(BiliError::Api {
                code: self.code,
                message: self.message.clone(),
            })
        }
    }

    /// Consume the response, returning the `data` field.
    ///
    /// # Errors
    ///
    /// Returns [`BiliError::Api`] if `code` is non-zero, or
    /// [`BiliError::NullData`] if `data` is `None`.
    pub fn into_data(self, endpoint: &str) -> Result<T, BiliError> {
        if self.code != 0 {
            return Err(BiliError::Api {
                code: self.code,
                message: self.message,
            });
        }
        self.data.ok_or_else(|| BiliError::NullData {
            endpoint: endpoint.to_string(),
        })
    }
}
