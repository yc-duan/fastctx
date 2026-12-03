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

/// The answer to the question `id` as the frames it goes in: one when it
/// fits; else in parts for a member that reads them, or an explicit error;
/// and whether they carry the answer as made.
pub(super) fn frames(id: u64, answer: Result<Told, String>, parts: bool) -> (Vec<Down>, bool) {
    let whole = Down::Told { id, answer };
    let size = wire::encode(&whole).len();
    if size <= PART_AT_MOST || (!parts && size <= wire::MAX_CONTROL_FRAME) {
        return (vec![whole], true);
    }
    let Down::Told { mut answer, .. } = whole else { unreachable!("made above") };
    let text = serde_json::to_string(&answer).expect("answers serialize");
    // A stream's succession given whole that is too large only with the mark
    // of its facts goes without it, as to an asker of a release before: its
    // asker asks whole again next time rather than being answered nothing.
    if (!parts || text.len() > wire::PARTS_AT_MOST)
        && let Ok(Told::Assets { reply: Reply::Succession { mark, .. } }) = &mut answer
        && mark.is_some()
    {
        *mark = None;
        return frames(id, answer, parts);
    }
    let too_large = |why: String| (vec![Down::Told { id, answer: Err(why) }], false);
    if !parts {
        return too_large(format!(
            "the hub's answer is {} bytes, more than this release of Fastctx reads in one frame; update it",
            text.len()
        ));
    }
    if text.len() > wire::PARTS_AT_MOST {
        return too_large(too_large_in_parts(text.len()));
    }
    // The total is not known yet; reserve the widest possible counters.
    let overhead = wire::encode(&Down::Part { id, index: u32::MAX, total: u32::MAX, text: String::new() }).len();
    let room = wire::MAX_CONTROL_FRAME.min(PART_AT_MOST) - overhead;
    let mut pieces = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let end = prefix(rest, room);
        let (piece, after) = rest.split_at(end);
        pieces.push(piece.to_string());
        rest = after;
    }
    let total = u32::try_from(pieces.len()).expect("parts are few");
    (
        pieces
            .into_iter()
            .enumerate()
            .map(|(index, text)| Down::Part { id, index: index as u32, total, text })
            .collect(),
        true,
    )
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
