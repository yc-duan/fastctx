//! An event as the timeline keeps it. The host's raw record of an item or a
//! message, which the event carries for the machine it lives on, often
//! repeats the bytes of a picture the event already holds once (a tool's
//! output, a message's own blocks); the timeline keeps that raw record
//! without the bytes of each image or sound it repeats, and with those of any it
//! alone holds. An event so kept is always written with the likeness of the
//! event as the host told it, so that a later writing of the same event is
//! known to be the same, whichever form an earlier release kept it in: a
//! kept event is never written again only for the way it keeps its media.

use std::collections::HashSet;

use fastctx_content::v2::{EVENT, Entry, OVERSIZED};
use fastctx_types::session::{Happened, SessionEvent};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// `event` without the media bytes its raw record repeats; `None` when
/// it repeats none.
pub(super) fn form(event: &SessionEvent) -> Option<SessionEvent> {
    let detail = match &event.happened {
        Happened::Heard { message: Some(message), .. } => Some(&message.detail),
        Happened::Began { item, .. } | Happened::Updated { item, .. } | Happened::Finished { item, .. } => {
            item.detail.as_ref()
        }
        _ => None,
    }?;
    if !carries(detail) {
        return None;
    }
    // The payloads the event holds outside its raw record, by their bytes.
    let mut kept = event.clone();
    let raw = match &mut kept.happened {
        Happened::Heard { message: Some(message), .. } => std::mem::take(&mut message.detail),
        Happened::Began { item, .. } | Happened::Updated { item, .. } | Happened::Finished { item, .. } => {
            item.detail.take().unwrap_or_default()
        }
        _ => return None,
    };
    let mut elsewhere = HashSet::new();
    payloads(&serde_json::to_value(&kept).ok()?, &mut elsewhere);
    let mut raw = raw;
    if !strip(&mut raw, &elsewhere) {
        return None;
    }
    match &mut kept.happened {
        Happened::Heard { message: Some(message), .. } => message.detail = raw,
        Happened::Began { item, .. } | Happened::Updated { item, .. } | Happened::Finished { item, .. } => {
            item.detail = Some(raw);
        }
        _ => return None,
    }
    Some(kept)
}

/// Whether `value` holds media bytes anywhere.
pub(super) fn carries(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            media_data(map).is_some_and(|data| !data.is_empty())
                || matches!(
                    map.get("type").and_then(Value::as_str),
                    Some("audio" | "input_audio" | "input_image" | "image")
                ) && ["data", "base64", "audio", "image_url"]
                    .iter()
                    .any(|key| map.get(*key).is_some_and(|v| v.is_string() || v.is_object()))
                || map.values().any(carries)
        }
        Value::Array(items) => items.iter().any(carries),
        Value::String(text) => {
            text.starts_with("data:audio/") || inline_payload(text).is_some_and(|payload| !payload.is_empty())
        }
        _ => false,
    }
}

/// The digest of a picture's base64 bytes, as they are compared.
fn digest(payload: &str) -> [u8; 32] {
    Sha256::digest(payload.as_bytes()).into()
}

/// Adds to `found` the digest of every picture's bytes in `value`: in a raw
/// record's forms (`image_data`), inline, or as the World holds a tool's
/// picture (`Content::Image`, `{"type": "image", "mime": …, "base64": …}`).
fn payloads(value: &Value, found: &mut HashSet<[u8; 32]>) {
    match value {
        Value::Object(map) => {
            let held = media_data(map).or_else(|| {
                (map.get("type").and_then(Value::as_str) == Some("image"))
                    .then(|| map.get("base64")?.as_str())
                    .flatten()
            });
            if let Some(payload) = held.filter(|payload| !payload.is_empty()) {
                found.insert(digest(payload));
            }
            map.values().for_each(|value| payloads(value, found));
        }
        Value::Array(items) => items.iter().for_each(|value| payloads(value, found)),
        Value::String(text) => {
            if let Some(payload) = inline_payload(text).filter(|payload| !payload.is_empty()) {
                found.insert(digest(payload));
            }
        }
        _ => {}
    }
}

/// Leaves out of `value` the bytes of each media payload in it that `elsewhere`
/// holds, keeping its shape; says whether it left out any.
fn strip(value: &mut Value, elsewhere: &HashSet<[u8; 32]>) -> bool {
    match value {
        Value::Object(map) => {
            let repeated = media_data(map).is_some_and(|data| !data.is_empty() && elsewhere.contains(&digest(data)));
            if repeated {
                if let Some(Value::Object(source)) = map.get_mut("source")
                    && let Some(Value::String(data)) = source.get_mut("data")
                {
                    data.clear();
                }
                for field in ["data", "result"] {
                    if let Some(Value::String(data)) = map.get_mut(field) {
                        data.clear();
                    }
                }
            }
            map.values_mut().fold(repeated, |left, value| strip(value, elsewhere) || left)
        }
        Value::Array(items) => items.iter_mut().fold(false, |left, value| strip(value, elsewhere) || left),
        Value::String(text) => match inline_payload(text) {
            Some(payload) if !payload.is_empty() && elsewhere.contains(&digest(payload)) => {
                let kept = text.len() - payload.len();
                text.truncate(kept);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// The base64 bytes of media in a raw record: Claude's image block
/// `{"type": "image", "source": {"type": "base64", "data": …}}`, an MCP image or audio block
/// as Codex keeps it `{"type": "image", "mimeType": …, "data": …}`, or a
/// Codex image generation's `{"type": "imageGeneration", "result": …}`.
fn media_data(map: &serde_json::Map<String, Value>) -> Option<&str> {
    match map.get("type").and_then(Value::as_str)? {
        "audio" => map.get("data")?.as_str(),
        "image" => match map.get("source") {
            Some(source) => {
                let source = source.as_object()?;
                if source.get("type").and_then(Value::as_str) != Some("base64") {
                    return None;
                }
                source.get("data")?.as_str()
            }
            None => map.get("data")?.as_str(),
        },
        "imageGeneration" => map.get("result")?.as_str(),
        _ => None,
    }
}

/// The payload of media written inline as `data:image/…;base64,…`.
fn inline_payload(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("data:image/").or_else(|| text.strip_prefix("data:audio/"))?;
    rest.split_once(";base64,").map(|(_, payload)| payload)
}

/// The image blocks present in a delivered answer, including ones that
/// only the job retained because the host clipped its transcript.
pub(super) fn pictures(tool: &fastctx_types::session::Tool) -> usize {
    let count = tool.output.iter().filter(|part| matches!(part, fastctx_types::session::Content::Image { .. })).count();
    if count != 0 {
        return count;
    }
    tool.run.as_ref().map_or(0, |run| {
        run.spans
            .iter()
            .filter(|part| matches!(part.piece, fastctx_types::run_facts::DisplayPiece::Image { .. }))
            .count()
    })
}

/// Detect native media even when the host supplies no duplicate raw detail.
/// Plain text containing a filename or a MIME type is still text.
pub(super) fn media(event: &SessionEvent) -> bool {
    use fastctx_types::session::{Content, What};
    let content = |part: &Content| match part {
        Content::Image { .. } => true,
        Content::ImageUrl { url } | Content::AudioUrl { url } => url.starts_with("data:"),
        Content::Other { block } => carries(block),
        _ => false,
    };
    match &event.happened {
        Happened::Heard { message: Some(message), .. } => {
            carries(&message.detail)
                || message.content.iter().chain(&message.hook_fragments).any(carries)
                || carries(&message.presentation)
        }
        Happened::Began { item, .. } | Happened::Updated { item, .. } | Happened::Finished { item, .. } => {
            item.detail.as_ref().is_some_and(carries)
                || matches!(&item.what, What::Tool(tool) if tool.output.iter().any(content) || carries(&tool.input) || pictures(tool)>0)
        }
        _ => false,
    }
}

/// Large authored messages remain readable offline. Full tool results and
/// host records are fetched when the reader asks to expand them.
pub(super) fn reading(event: &SessionEvent) -> bool {
    use fastctx_types::session::What;
    match &event.happened {
        Happened::Heard { .. } => true,
        Happened::Began { item, .. } | Happened::Updated { item, .. } | Happened::Finished { item, .. } => {
            matches!(item.what, What::Message { .. } | What::Thinking { .. } | What::Plan { .. })
        }
        _ => false,
    }
}

pub(crate) fn object_of(event: &SessionEvent) -> Result<Option<Vec<u8>>, serde_json::Error> {
    match form(event) {
        Some(stored) => serde_json::to_vec(&stored).map(Some),
        None => {
            let encoded = serde_json::to_vec(event)?;
            Ok((encoded.len() >= fastctx_content::RECORD_BYTES || media(event)).then_some(encoded))
        }
    }
}

/// The likeness the record `body` keeps or makes of its event: told by an
/// event kept apart, made of an event kept whole.
pub(super) fn likeness_in(body: &[u8]) -> Option<[u8; 32]> {
    match body.split_first() {
        Some((&OVERSIZED, told)) => {
            let told: Value = serde_json::from_slice(told).ok()?;
            serde_json::from_value(told.get("likeness")?.clone()).ok()
        }
        Some((&EVENT, encoded)) => {
            let event: SessionEvent = serde_json::from_slice(encoded).ok()?;
            let content: [u8; 32] = Sha256::digest(encoded).into();
            Some(super::identity::likeness_of(&event, &content))
        }
        _ => None,
    }
}

/// Whether `entry` already keeps what the record `body` with `objects`
/// would: the same record, or a record of the same event as the host told it.
pub(super) fn unchanged(entry: &Entry, body: &[u8], objects: &[fastctx_content::ObjectRef]) -> bool {
    (entry.body == body && entry.objects == objects)
        || likeness_in(&entry.body).is_some_and(|kept| likeness_in(body) == Some(kept))
}

#[cfg(test)]
#[path = "stored_tests.rs"]
mod tests;
