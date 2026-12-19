//! Wire placeholders for old, unsupported calls and receipts. Only a
//! refusal can be returned. Never put their arguments in diagnostics.

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Payload(serde_json::Value);

impl std::fmt::Debug for Payload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[retired operation]")
    }
}
