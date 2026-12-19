//! Hub answers as whole frames or JSON text parts that fit the reader's limit.

use fastctx_net::wire::{self, Down, Told};
use fastctx_types::assets::Reply;

/// The most bytes of an answer that go in one frame to a member that reads
/// answers in parts. A frame being written holds up every other on the
/// connection, a pong, a stop or a word for a conversation among them: at
/// the 35–55 KiB a second slow lines were measured to take, a part of a
/// quarter of a megabyte held them up for five seconds (`interaction-latency`).
/// The format is the one every member that reads parts reads; only its
/// pieces are smaller.
const PART_AT_MOST: usize = 32 * 1024;

/// A wire-ready reply occupies exactly the bytes charged to the queue.
/// A multipart reply carries its classification through its last part.
pub(crate) struct Encoded {
    pub bytes: Vec<u8>,
    pub kind: &'static str,
    pub id: u64,
    pub last: bool,
}

pub(super) fn frames(id: u64, answer: Result<Told, String>, parts: bool, packed: bool) -> (Vec<Encoded>, bool) {
    let kind = crate::egress::told(&answer);
    // Keep small interactive replies off the compressor. Large inventories
    // enter here on the worker that owns their read permit.
    let inventory = packed
        && matches!(
            &answer,
            Ok(Told::Directory { .. }
                | Told::OwnedRecords { response: fastctx_types::owned_records::Response::Replicas { .. } }
                | Told::Assets {
                    reply: Reply::Holdings { .. }
                        | Reply::Tops { .. }
                        | Reply::Streams { .. }
                        | Reply::Succession { .. }
                        | Reply::SyncStatus { .. }
                })
        );
    let encode = |frame: &Down| {
        let bytes = wire::encode(frame);
        if inventory { wire::pack_control(bytes) } else { bytes }
    };
    let whole = Down::Told { id, answer };
    let bytes = wire::encode(&whole);
    if bytes.len() <= PART_AT_MOST || (!parts && bytes.len() <= wire::MAX_CONTROL_FRAME) {
        let bytes = if inventory { wire::pack_control(bytes) } else { bytes };
        return (vec![Encoded { bytes, kind, id, last: true }], true);
    }
    drop(bytes);
    let Down::Told { mut answer, .. } = whole else { unreachable!("made above") };
    let text = serde_json::to_string(&answer).expect("answers serialize");
    if (!parts || text.len() > wire::PARTS_AT_MOST)
        && let Ok(Told::Assets { reply: Reply::Succession { mark, .. } }) = &mut answer
        && mark.take().is_some()
    {
        drop(text);
        return frames(id, answer, parts, packed);
    }
    drop(answer);
    if !parts || text.len() > wire::PARTS_AT_MOST {
        let reason = if parts {
            too_large_in_parts(text.len())
        } else {
            format!(
                "the hub's answer is {} bytes, more than this release of Fastctx reads in one frame; update it",
                text.len()
            )
        };
        let bytes = wire::encode(&Down::Told { id, answer: Err(reason) });
        return (vec![Encoded { bytes, kind: "told/error", id, last: true }], false);
    }

    let overhead = wire::encode(&Down::Part { id, index: u32::MAX, total: u32::MAX, text: String::new() }).len();
    let room = wire::MAX_CONTROL_FRAME.min(PART_AT_MOST) - overhead;
    let mut pieces = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let (piece, after) = rest.split_at(prefix(rest, room));
        pieces.push(piece);
        rest = after;
    }
    let total = u32::try_from(pieces.len()).expect("parts are few");
    let encoded = pieces
        .into_iter()
        .enumerate()
        .map(|(index, piece)| {
            let index = index as u32;
            let mut bytes = encode(&Down::Part { id, index, total, text: piece.to_owned() });
            bytes.shrink_to_fit();
            Encoded { bytes, kind, id, last: index + 1 == total }
        })
        .collect();
    (encoded, true)
}

/// What a member that reads answers in parts is told of one whose JSON came
/// to `bytes`, more than the hub sends in parts.
pub(crate) fn too_large_in_parts(bytes: usize) -> String {
    format!("the hub's answer is {bytes} bytes, more than {} it sends in parts", wire::PARTS_AT_MOST)
}

/// A UTF-8 prefix whose JSON string contents take at most `room` bytes.
fn prefix(text: &str, room: usize) -> usize {
    let mut used = 0;
    let mut end = 0;
    for &byte in text.as_bytes().iter().take(wire::PART) {
        // serde_json leaves UTF-8 bytes intact, doubles these escapes, and
        // writes the remaining ASCII controls as six-byte Unicode escapes.
        let size = match byte {
            b'"' | b'\\' | b'\x08' | b'\t' | b'\n' | b'\x0c' | b'\r' => 2,
            0..=0x1f => 6,
            _ => 1,
        };
        if used + size > room {
            break;
        }
        used += size;
        end += 1;
    }
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    assert!(end > 0, "a part must fit at least one character");
    end
}
