//! Words for an Antigravity turn as ACP content blocks: text as it is
//! written, the images attached on this machine as image blocks.

use base64::Engine as _;
use fastctx_hosts::codex::Input;
use serde_json::{Value, json};

/// The largest image handed to Antigravity whole.
const IMAGE_BYTES: u64 = 20 << 20;

pub(crate) fn blocks(input: &Input) -> Vec<Value> {
    match input {
        Input::Text(text) | Input::Skill { text, .. } | Input::ToolOutput { output: text, .. } => {
            vec![text_block(text)]
        }
        Input::Messages(messages) => messages
            .iter()
            .flat_map(|message| {
                std::iter::once(text_block(&message.text)).chain(message.images.iter().map(|path| image_block(path)))
            })
            .collect(),
    }
}

fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// An image block of the file at `path`, or a line saying why it is not
/// there: the words go in either way.
fn image_block(path: &str) -> Value {
    let mime = match std::path::Path::new(path).extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase) {
        Some(ext) if ext == "png" => "image/png",
        Some(ext) if ext == "jpg" || ext == "jpeg" => "image/jpeg",
        Some(ext) if ext == "gif" => "image/gif",
        Some(ext) if ext == "webp" => "image/webp",
        _ => return text_block(&format!("[an image attached at {path} is of a kind Antigravity is not given]")),
    };
    match fastctx_platform::disk::metadata(path) {
        Ok(found) if found.len() > IMAGE_BYTES => {
            return text_block(&format!("[an image attached at {path} is larger than {} MiB]", IMAGE_BYTES >> 20));
        }
        Ok(_) => {}
        Err(error) => return text_block(&format!("[an image attached at {path} could not be read: {error}]")),
    }
    match fastctx_platform::disk::read(path) {
        Ok(bytes) => json!({
            "type": "image",
            "mimeType": mime,
            "data": base64::engine::general_purpose::STANDARD.encode(bytes),
        }),
        Err(error) => text_block(&format!("[an image attached at {path} could not be read: {error}]")),
    }
}
