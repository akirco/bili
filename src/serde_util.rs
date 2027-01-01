//! Small serde helpers shared by several response-model modules.

/// Treat JSON `null` like a missing field when a `Vec`/map field is declared
/// as non-optional (Bilibili occasionally returns `null` for empty lists).
///
/// Usage:
///
/// ```ignore
/// #[serde(default, deserialize_with = "crate::serde_util::null_as_default")]
/// pub tags: Vec<String>,
/// ```
// Only `comment`, `fav`, `live`, `message`, `user` and `video` have fields
// that need this; gate on the same set so a lean build does not warn about an
// unused helper.
#[cfg(any(
    feature = "comment",
    feature = "fav",
    feature = "live",
    feature = "message",
    feature = "user",
    feature = "video"
))]
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + serde::Deserialize<'de>,
{
    use serde::Deserialize;
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Accept either a JSON number or a numeric string for an integer field.
///
/// Bilibili is inconsistent here: the same logical field can be `213` on one
/// endpoint and `"213"` on another. `null` falls back to `T::default()`.
///
/// Usage:
///
/// ```ignore
/// #[serde(default, deserialize_with = "crate::serde_util::string_or_number")]
/// pub duration: i64,
/// ```
#[cfg(any(feature = "user", feature = "video", feature = "search"))]
pub(crate) fn string_or_number<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + std::str::FromStr,
    T::Err: std::fmt::Display,
{
    use serde::Deserialize;
    use serde::de::Error as _;

    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Number(number) => {
            let text = number.to_string();
            text.parse()
                .map_err(|e| D::Error::custom(format!("invalid number {text}: {e}")))
        }
        serde_json::Value::String(text) => text
            .parse()
            .map_err(|e| D::Error::custom(format!("invalid numeric string {text:?}: {e}"))),
        serde_json::Value::Null => Ok(T::default()),
        other => Err(D::Error::custom(format!(
            "expected a number or numeric string, got {other}"
        ))),
    }
}
