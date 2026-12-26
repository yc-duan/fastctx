//! Host results are carried by the existing metadata event, so older
//! readers can still read the same conversation and its tool calls.

use crate::{NoticeId, attachments::Attachment};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Sound returns opaque resource URIs. They are identifiers only:
/// a transfer still requires a receipt in the requesting conversation.
pub fn sound_resource(uri: &str) -> Option<NoticeId> {
    let suffix = uri.strip_prefix("sediment://file_")?;
    if suffix.is_empty()
        || suffix.len() > 256
        || !suffix.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    if suffix.len() <= 58 && suffix.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return NoticeId::try_from(format!("sound-{suffix}")).ok();
    }
    // Preserve case and punctuation of resource ids that are not notice ids.
    use sha2::{Digest, Sha256};
    let digest = format!("{:x}", Sha256::digest(uri.as_bytes()));
    NoticeId::try_from(format!("sound-id-{}", &digest[..40])).ok()
}

pub fn attachment_id(raw: &str) -> Result<NoticeId, String> {
    if let Some(id) = sound_resource(raw) {
        return Ok(id);
    }
    NoticeId::try_from(raw).map_err(|e| e.to_string())
}

#[derive(Serialize, Deserialize)]
pub struct Wave {
    pub ms: u64,
    pub peaks: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename = "sound")]
pub struct Sound {
    pub id: NoticeId,
    pub item: String,
    pub files: Vec<Attachment>,
    pub missing: Vec<String>,
    #[serde(default)]
    pub waves: BTreeMap<NoticeId, Wave>,
}

impl Sound {
    pub fn metadata(&self) -> Value {
        serde_json::json!({ "fastctx_generated": self })
    }

    pub fn read(metadata: &Value) -> Option<Self> {
        let result = metadata.get("fastctx_generated")?;
        if result["kind"] != "sound" {
            return None;
        }
        let sound: Self = serde_json::from_value(result.clone()).ok()?;
        sound.id.as_str().starts_with("sound-result-").then_some(sound)
    }

    pub fn description(&self) -> String {
        let mut names = self.files.iter().map(|file| format!("{} ({})", file.file.name, file.id)).collect::<Vec<_>>();
        names.extend(self.missing.iter().map(|name| format!("{name} (not saved)")));
        names.join(", ")
    }
}
