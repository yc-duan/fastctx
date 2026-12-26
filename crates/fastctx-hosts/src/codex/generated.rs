//! Official app results can contain short-lived bearer links. Only the
//! terminal Sound notification can start a download. Re-reading the thread
//! projects the same item without the links, never another transfer.

use fastctx_types::{NoticeId, session::Content};
use serde_json::Value;

#[derive(Clone)]
pub struct SoundFile {
    pub id: NoticeId,
    pub name: String,
    pub mime: &'static str,
    pub size: Option<u64>,
    pub url: Option<String>,
}

impl std::fmt::Debug for SoundFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundFile").field("id", &self.id).field("size", &self.size).finish_non_exhaustive()
    }
}

const DOWNLOAD: &str = "openai/downloadUrl";

pub(super) fn sound(item: &Value) -> bool {
    item["type"] == "mcpToolCall"
        && item["server"] == "codex_apps"
        && item["appContext"]["connectorId"] == "connector_openai_audiogen"
}

pub(super) fn files(item: &Value) -> Vec<SoundFile> {
    if !sound(item)
        || item["status"] != "completed"
        || !item["error"].is_null()
        || item["result"]["isError"] == true
        || !matches!(
            item["tool"].as_str(),
            Some("sound.generate_audio" | "sound.get_audio_result" | "sound.extend_audio" | "sound.get_voice")
        )
    {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    item["result"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| {
            if block["type"] != "resource_link" {
                return None;
            }
            let id = fastctx_types::session::generated::sound_resource(block["uri"].as_str()?)?;
            let (mime, ext) = match block["mimeType"].as_str()? {
                "audio/wav" | "audio/x-wav" => ("audio/wav", ".wav"),
                "application/octet-stream" if block["name"].as_str()?.ends_with(".dat") => {
                    ("application/octet-stream", ".dat")
                }
                _ => return None,
            };
            if !seen.insert(id.clone()) {
                return None;
            }
            let name = block["name"]
                .as_str()
                .filter(|name| {
                    name.len() <= 160
                        && name.ends_with(ext)
                        && !name.starts_with('.')
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                })
                .map(str::to_string)
                .unwrap_or_else(|| format!("{id}{ext}"));
            let url = block["_meta"][DOWNLOAD].as_str().filter(|s| s.len() <= 16384).map(str::to_string);
            Some(SoundFile { id, name, mime, size: block["size"].as_u64(), url })
        })
        .collect()
}

/// The download URL is a transport credential, not part of a receipt.
/// Keep the ordinary MCP metadata and resource identities intact.
pub(super) fn public_item(item: &Value) -> Option<Value> {
    fn has_link(value: &Value) -> bool {
        match value {
            Value::Object(fields) => fields.contains_key(DOWNLOAD) || fields.values().any(has_link),
            Value::Array(blocks) => blocks.iter().any(has_link),
            _ => false,
        }
    }
    if item["type"] != "mcpToolCall" || !has_link(&item["result"]) {
        return None;
    }
    fn clean(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove(DOWNLOAD);
                map.values_mut().for_each(clean);
            }
            Value::Array(values) => values.iter_mut().for_each(clean),
            _ => {}
        }
    }
    let mut result = item.clone();
    clean(&mut result["result"]);
    Some(result)
}

/// Generated images are usually plain base64. A JPEG starts with a slash,
/// and the animation variant is a GIF, not a PNG with a different name.
pub(super) fn picture(image: &str) -> Content {
    let mime = if image.starts_with("/9j/") {
        "image/jpeg"
    } else if image.starts_with("R0lGODlh") || image.starts_with("R0lGODdh") {
        "image/gif"
    } else if image.starts_with("UklGR") {
        "image/webp"
    } else if image.starts_with("iVBOR") {
        "image/png"
    } else {
        let lower = image.get(..image.len().min(12)).unwrap_or_default().to_ascii_lowercase();
        let uri =
            ["data:image/", "http://", "https://", "file://", "app://"].iter().any(|prefix| lower.starts_with(prefix));
        let drive = image.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && image.as_bytes().get(1) == Some(&b':')
            && image.as_bytes().get(2).is_some_and(|byte| matches!(byte, b'/' | b'\\'));
        if uri || image.starts_with('/') || image.starts_with(r"\\") || drive {
            return super::items::image_content(image);
        }
        "image/png"
    };
    Content::Image { mime: mime.into(), base64: image.into() }
}
