//! Codex closes the entire stdio connection on an 8 MiB JSON line. Fit the
//! batch before projecting it so both the model and the timeline identify
//! exactly the same images. Keep the capture itself unchanged.

use fastctx_types::run::{OutputPiece, RunReply};
use fastctx_types::run_facts::DisplayPiece;
use std::cmp::Reverse;

// Encoded, not decoded, bytes. Leave room for text and the RPC envelope.
// The adapter checks the actual serialized line too, including any notices.
pub(crate) const ENCODED: usize = (8 << 20) - (256 << 10);

pub fn oversized(pieces: &[OutputPiece]) -> bool {
    pieces
        .iter()
        .map(|p| match p {
            OutputPiece::Image { base64, .. } => base64.len(),
            _ => 0,
        })
        .sum::<usize>()
        > ENCODED
}

/// An older executor may have projected a larger batch. The digest is of
/// the encoding that reaches the caller, not of the pre-fit image.
pub fn adapt(reply: &mut RunReply) {
    fit(&mut reply.output.pieces);
    let Some(facts) = &mut reply.run else { return };
    let mut pictures = reply.output.pieces.iter().filter_map(|p| match p {
        OutputPiece::Image { mime, width, height, base64, .. } => Some((mime, width, height, base64)),
        _ => None,
    });
    for span in &mut facts.spans {
        if let DisplayPiece::Image { image, .. } = span.piece
            && let Some((mime, width, height, data)) = pictures.next()
        {
            span.piece = super::projection::shown_image(image, mime, *width, *height, data);
        }
    }
}

pub fn fit(pieces: &mut [OutputPiece]) {
    if !oversized(pieces) {
        return;
    }
    let mut total = 0;
    let mut images = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        if let OutputPiece::Image { base64, .. } = piece {
            total += base64.len();
            images.push((index, base64.len()));
        }
    }
    // Start with the heaviest frames. Recalculate the fair share after
    // each encoding: one photographic PNG often pays for the entire batch.
    images.sort_unstable_by_key(|&(index, size)| (Reverse(size), index));
    let mut available = ENCODED;
    for (i, &(index, size)) in images.iter().enumerate() {
        if total <= available {
            break;
        }
        let share = available / (images.len() - i);
        // Smaller frames can keep their bytes. Redistribute their unused share.
        let mut room = share;
        for (j, &(_, small)) in images[i + 1..].iter().rev().enumerate() {
            if small >= room {
                break;
            }
            room += (room - small) / (images.len() - i - j - 1);
        }
        let OutputPiece::Image { mime, width, height, base64, scaled_from } = &mut pieces[index] else {
            unreachable!();
        };
        if let Ok((format, w, h, data)) = super::present::refit(mime, base64, room / 4 * 3) {
            if (*width, *height) != (w, h) && scaled_from.is_none() {
                *scaled_from = Some([*width, *height]);
            }
            *mime = format;
            *width = w;
            *height = h;
            *base64 = data;
        }
        available = available.saturating_sub(base64.len());
        total -= size;
    }
}
