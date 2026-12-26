//! The model chooses one source and one time window per call.

use fastctx_types::media::{Modality, Page, Selection, Source, TOOL};
use serde_json::{Value, json};

use super::{Answer, Arc, Call, Content, Reply, Session};

pub(crate) fn definition() -> Value {
    json!({
        "name": TOOL,
        "description": "Read a video, animation (GIF, APNG, WebP) or audio recording where it is stored. Use machine (as in on) with an absolute path, or just attachment_id for a file sent here. For Sound, use the WAV's sediment://file_… URI as attachment_id. For editing an original image or continuing Sound from its signed .dat, use prepare_media instead. Use fastctx attachment fetch URI in run for a local copy. Keep temporary download links private. Use modalities: [] for metadata. Sample frames for an overview, then narrow start/end (seconds). Animations play once. To continue, repeat the same arguments with cursor set to next_cursor. In exec, pass image blocks to image(block), audio blocks to audio(block), and text blocks to text(block.text).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "machine": { "type": "string", "description": "The computer holding the path." },
                "path": { "type": "string", "description": "Absolute local file path on machine." },
                "attachment_id": { "type": "string", "description": "An attachment ID or Sound resource URI from this conversation." },
                "modalities": { "type": "array", "items": { "type": "string", "enum": ["frames", "audio"] }, "uniqueItems": true, "description": "Defaults to frames for video, audio for sound alone. Request both to listen while watching." },
                "start": { "type": "number", "minimum": 0, "description": "First second, inclusive." },
                "end": { "type": "number", "exclusiveMinimum": 0, "description": "End second, exclusive. Defaults to the end of the file." },
                "fps": { "type": "number", "exclusiveMinimum": 0, "maximum": 30, "description": "Frames per second. Omit for up to 8 evenly spaced samples." },
                "resolution": {
                    "description": "Maximum short side in pixels or exact width and height (up to 2048 each). Alternatively low, medium (default), high cap the long edge at 480, 800 or 1600. High also returns 48 kHz audio instead of 24 kHz.",
                    "anyOf":[
                        { "type":"integer","minimum":64,"maximum":2048 },
                        { "type":"object","properties":{
                            "width":{"type":"integer","minimum":1,"maximum":2048},
                            "height":{"type":"integer","minimum":1,"maximum":2048}
                        },"required":["width","height"],"additionalProperties":false },
                        { "type":"string","enum":["low","medium","high"] }
                    ]
                },
                "cursor": { "type": "string" }
            },
            "additionalProperties": false
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": false }
    })
}

pub(super) fn source(arguments: &mut Value) -> Result<Source, String> {
    let fields = arguments.as_object_mut().ok_or("expected an object")?;
    let get = |v: Value| v.as_str().map(str::to_owned).ok_or("a file name, machine or id must be a string");
    let source = match (fields.remove("machine"), fields.remove("path"), fields.remove("attachment_id")) {
        (Some(machine), Some(path), None) => Source::File {
            machine: fastctx_types::access::Written::parse(&get(machine)?).map_err(|e| e.to_string())?,
            path: get(path)?,
        },
        (None, None, Some(id)) => {
            Source::Attachment { id: fastctx_types::session::generated::attachment_id(&get(id)?)? }
        }
        _ => return Err("give machine and path together, or just attachment_id".into()),
    };
    Ok(source)
}

fn request(mut arguments: Value) -> Result<(Source, Selection), String> {
    let source = source(&mut arguments)?;
    let selection = serde_json::from_value(arguments).map_err(|error| error.to_string())?;
    Ok((source, selection))
}

impl Session {
    pub(crate) async fn read_media(self: &Arc<Self>, arguments: Value, meta: Option<&Value>) -> Answer {
        let (source, selection) = match request(arguments) {
            Ok(args) => args,
            Err(error) => return Answer::error(error),
        };
        let whereabouts = match self.whereabouts(meta).await {
            Ok(here) => here,
            Err(error) => return Answer::error(error),
        };
        let wants_sound = selection.modalities.as_ref().map(|items| items.contains(&Modality::Audio));
        let item = self.woken().then(|| meta?.get("callId")?.as_str().map(str::to_owned)).flatten();
        let call =
            Call::ReadMedia { resident: whereabouts.resident.clone(), item, source, selection: Box::new(selection) };
        let result = async {
            let mut client = self.client(meta).await?;
            client.call(call).await.map_err(|error| error.to_string())
        }
        .await;
        let mut answer = match result {
            Ok(Reply::Media(page)) => present(*page, wants_sound),
            Ok(_) => Answer::error("the node did not return a media page".to_owned()),
            Err(error) => Answer::error(error),
        };
        self.add_waiting_words(&whereabouts, &mut answer, meta).await;
        answer
    }
}

fn present(page: Page, wants_sound: Option<bool>) -> Answer {
    let seconds = |us: u64| us as f64 / 1e6;
    // Codex can replace an MCP audio block with an omission notice if
    // its model catalog does not describe the current model.
    let audio_status = if page.wav.is_some() {
        if page.model_accepts_audio == Some(true) { "provided" } else { "model_support_unknown" }
    } else if !wants_sound.unwrap_or(page.width.is_none() && page.has_audio) {
        "not_requested"
    } else if !page.has_audio {
        "no_audio_track"
    } else if page.model_accepts_audio == Some(false) {
        "model_does_not_accept_audio"
    } else {
        "no_samples_in_window"
    };
    let info = json!({
        "duration_seconds":seconds(page.duration_us), "width":page.width, "height":page.height,
        "source_fps":page.source_fps,"has_audio":page.has_audio,"window_seconds":page.window_us.map(seconds),
        "frame_count":page.frames.len(),"timestamp_basis":"source_pts","audio_status":audio_status,
        "model_accepts_audio":page.model_accepts_audio,"next_cursor":page.next_cursor,
    });
    let mut answer = Answer::text(info.to_string(), false);
    for frame in page.frames {
        answer.content.push(Content::Text(format!("Frame at {:.6} seconds:", seconds(frame.timestamp_us))));
        answer.content.push(Content::Sample { mime: "image/jpeg", base64: frame.jpeg });
    }
    if let Some(base64) = page.wav {
        answer.content.push(Content::Text(format!("Audio from {:.6} seconds:", seconds(page.window_us[0]))));
        answer.content.push(Content::Sample { mime: "audio/wav", base64 });
    }
    answer
}
