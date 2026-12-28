//! Opt-in packing of completed replies. Both direct and relayed
//! calls use the same path. A packed result that fits in the envelope
//! needs no second connection. Other calls keep the original format.

use crate::message::Body;
use crate::{data, reassembly::Reservation, wire};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_platform::readings::counter;
use fastctx_types::remote::{RemoteCall, RemoteReply, RemoteResult};

const MINIMUM: usize = 8 * 1024;
const INLINE_LIMIT: usize = 4 * 1024 * 1024;

pub(super) fn wanted(call: &RemoteCall) -> bool {
    matches!(
        call,
        RemoteCall::MemorySource { .. }
            | RemoteCall::Run { .. }
            | RemoteCall::CollectOutput { step: Some(fastctx_types::run::OutputStep::Read { .. }), .. }
            | RemoteCall::Thumbnail { .. }
            | RemoteCall::AttachmentThumbnail { .. }
            | RemoteCall::ReadMedia { .. }
            | RemoteCall::AgentUsage { .. }
            | RemoteCall::AgentCalls { .. }
            | RemoteCall::AgentLogins
            | RemoteCall::Timeline {
                request: fastctx_types::timeline_pages::TimelineAsk::Page { .. }
                    | fastctx_types::timeline_pages::TimelineAsk::Changes { .. }
            }
    )
}

/// Keep small commands and thumbnails on the ordinary path. Large media
/// replies should be serialized off the transport thread even for peers
/// that cannot unpack them. This only transforms the answer, never the job.
pub(super) fn prepare_off_line(result: &RemoteResult, packing: bool) -> bool {
    match result {
        Err(_) => false,
        Ok(RemoteReply::Run(run)) => {
            run.output.bytes >= MINIMUM as u64
                || run.run.as_ref().is_some_and(|facts| !facts.writes.is_empty() || !facts.steps.is_empty())
        }
        Ok(RemoteReply::Thumbnail(image)) => image.base64.len() >= wire::MAX_CONTROL_FRAME / 2,
        Ok(RemoteReply::Media(page)) => !page.frames.is_empty() || page.wav.is_some(),
        _ => packing,
    }
}

pub(super) enum Reply {
    Plain(Box<RemoteResult>),
    Packed { bytes: Vec<u8>, unpacked: u32 },
    Large(Vec<u8>),
}

impl Reply {
    pub(super) fn prepare(result: RemoteResult, packing: bool) -> Self {
        let plain = serde_json::to_vec(&result).expect("answers serialize");
        // Beyond the inline limit we will send the serialized bytes either
        // way. Release the original before allocating a compression buffer.
        let result = (plain.len() <= wire::MAX_CONTROL_FRAME).then_some(result);
        if packing
            && plain.len() >= MINIMUM
            && plain.len() <= data::MAX_BODY
            && let Some(bytes) = data::runs::pack(&plain)
            && (plain.len() > wire::MAX_CONTROL_FRAME || bytes.len() * 3 < plain.len() * 2)
        {
            counter("net.reply.plain_bytes").add(plain.len() as u64);
            counter("net.reply.zstd_bytes").add(bytes.len() as u64);
            return Self::Packed { bytes, unpacked: plain.len() as u32 };
        }
        match result {
            Some(result) => Self::Plain(Box::new(result)),
            None => Self::Large(plain),
        }
    }

    pub(super) fn inline(&self) -> Option<Body> {
        match self {
            Self::Plain(result) => Some(Body::Answer { result: (**result).clone() }),
            Self::Packed { bytes, unpacked }
                if (*unpacked as usize) <= INLINE_LIMIT && bytes.len() <= wire::MAX_CONTROL_FRAME * 3 / 4 =>
            {
                Some(Body::PackedAnswer { unpacked: *unpacked, data: STANDARD.encode(bytes) })
            }
            _ => None,
        }
    }

    pub(super) fn stream(self) -> (Vec<u8>, Option<u32>) {
        match self {
            Self::Plain(result) => (serde_json::to_vec(&result).expect("answers serialize"), None),
            Self::Packed { bytes, unpacked } => (bytes, Some(unpacked)),
            Self::Large(bytes) => (bytes, None),
        }
    }
}

pub(super) fn inline(encoded: &str, unpacked: u32) -> Result<RemoteResult, String> {
    if unpacked as usize > INLINE_LIMIT || encoded.len() > wire::MAX_CONTROL_FRAME {
        return Err("oversized inline answer".into());
    }
    let bytes = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
    parse(&bytes, Some(unpacked))
}

pub(super) fn parse(bytes: &[u8], unpacked: Option<u32>) -> Result<RemoteResult, String> {
    let Some(length) = unpacked else { return serde_json::from_slice(bytes).map_err(|e| e.to_string()) };
    let length = length as usize;
    if length > data::MAX_BODY || length <= bytes.len() {
        return Err("invalid packed answer length".into());
    }
    let _held = Reservation::new(length)?;
    let plain = data::runs::unpack(bytes, length as u64)?;
    serde_json::from_slice(&plain).map_err(|e| e.to_string())
}
