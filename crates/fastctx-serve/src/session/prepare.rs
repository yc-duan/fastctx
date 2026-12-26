//! Original media inputs for native tools, distinct from sampled playback.
use fastctx_types::media::{PREPARE, Reference};
use serde_json::{Value, json};

use super::{Answer, Arc, Call, Content, Reply, Session};

pub(crate) fn definition() -> Value {
    json!({
        "name":PREPARE,
        "description":"Prepare one original for image editing or Sound extension. Give machine + absolute path, an attachment_id (including the matching Sound .dat sediment://file_… URI), or a generated_image reference from this conversation. Inspect the returned image preview. In exec emit image blocks with image(block) and text with text(block.text), then END the cell. In a NEW step of this turn give the returned path to imagegen referenced_image_paths or Sound extend_audio source_state. Prepare each reference separately. Ordinary audio cannot replace a signed .dat. Never send download links. The path is read-only, temporary and only for Codex, not a shell path.",
        "inputSchema":{
            "type":"object",
            "properties":{
                "machine":{"type":"string","description":"Computer holding the file, as in on."},
                "path":{"type":"string","description":"The image or Sound .dat file on that computer."},
                "attachment_id":{"type":"string","description":"An attachment ID or a Sound .dat resource URI delivered here."},
                "generated_image":{"type":"object","properties":{"turn":{"type":"string"},"item":{"type":"string"}},"required":["turn","item"],"additionalProperties":false}
            },
            "additionalProperties":false
        },
        "annotations":{"readOnlyHint":true,"openWorldHint":false}
    })
}

fn reference(mut arguments: Value) -> Result<Reference, String> {
    let reference = if let Some(picture) = arguments.as_object_mut().and_then(|o| o.remove("generated_image")) {
        let field = |key: &str| picture[key].as_str().map(str::to_owned).ok_or("generated_image needs turn and item");
        Reference::Picture { turn: field("turn")?, item: field("item")? }
    } else {
        Reference::Source { source: super::media::source(&mut arguments)? }
    };
    if arguments.as_object().is_none_or(|v| !v.is_empty()) {
        return Err("prepare just one original at a time".into());
    }
    Ok(reference)
}

impl Session {
    pub(crate) async fn prepare_media(self: &Arc<Self>, arguments: Value, meta: Option<&Value>) -> Answer {
        let reference = match reference(arguments) {
            Ok(r) => r,
            Err(e) => return Answer::error(e),
        };
        let here = match self.whereabouts(meta).await {
            Ok(h) => h,
            Err(e) => return Answer::error(e),
        };
        if here.subagent {
            return Answer::error("Prepare the original in the main Codex conversation.".to_string());
        }
        let get = async {
            let mut client = self.client(meta).await?;
            let call = Call::PrepareMedia { resident: here.resident.clone(), turn: super::codex_turn(meta), reference };
            let Reply::MediaPrepared(file) = client.call(call).await.map_err(|e| e.to_string())? else {
                return Err("the node did not prepare a media reference".to_string());
            };
            let path = &file.path;
            let purpose = if file.preview.is_some() {
                "imagegen.referenced_image_paths"
            } else {
                "sound.extend_audio.source_state"
            };
            let mut answer=Answer::text(json!({"path":path,"bytes":file.size,"sha256":file.sha256,"use":purpose,"available":"next step of this turn; end this exec cell first"}).to_string(),false);
            if let Some(base64) = file.preview {
                answer.content.push(Content::Sample { mime: "image/jpeg", base64 });
            }
            Ok(answer)
        };
        let mut answer = get.await.unwrap_or_else(Answer::error);
        self.add_waiting_words(&here, &mut answer, meta).await;
        answer
    }
}
