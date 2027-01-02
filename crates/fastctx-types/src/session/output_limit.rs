//! A Responses tool result rejected for its number of content parts.
//! Codex may place the provider's entire JSON error in its message field.
//! Keep that field verbatim for diagnostics and older clients.

use serde::Deserialize;

#[derive(Debug, PartialEq, Eq)]
pub struct OutputItemLimit {
    pub maximum: u32,
    pub received: u32,
}

#[derive(Deserialize)]
struct Envelope {
    error: ProviderError,
}

#[derive(Deserialize)]
struct ProviderError {
    #[serde(rename = "type")]
    kind: String,
    message: String,
    param: Option<String>,
}

impl OutputItemLimit {
    /// Accept only the invalid-request envelope and the specific indexed
    /// output field. Other array limits and transient errors are unrelated.
    pub fn from_message(message: &str) -> Option<Self> {
        if message.len() > 32 * 1024 || !message.trim_start().starts_with('{') {
            return None;
        }
        let Envelope { error } = serde_json::from_str(message).ok()?;
        if error.kind != "invalid_request_error" {
            return None;
        }
        let detail = error.message.strip_prefix("Invalid response.create payload: ").unwrap_or(&error.message);
        let (field, counts) = detail
            .strip_prefix("Invalid '")?
            .split_once("': array too long. Expected an array with maximum length ")?;
        let index = field.strip_prefix("input[")?.strip_suffix("].output")?;
        if index.is_empty()
            || !index.bytes().all(|b| b.is_ascii_digit())
            || error.param.as_deref().is_some_and(|p| p != field)
        {
            return None;
        }
        let (maximum, received) = counts.split_once(", but got an array with length ")?;
        let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten();
        let maximum = number(maximum)?;
        let received = number(received.strip_suffix(" instead.")?)?;
        (maximum > 0 && received > maximum).then_some(Self { maximum, received })
    }
}
