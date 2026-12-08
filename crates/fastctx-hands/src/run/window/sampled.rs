//! Large captures decode bounded byte ranges through the ordinary terminal reader.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;

use fastctx_types::run::{OutputPiece, OutputSample, OutputWindow};

use super::super::allowance::Allowance;
use super::bytes;

/// Full terminal replay is reserved for captures within this fixed input budget.
pub(super) const REPLAY_BYTES: u64 = 8 * 1024 * 1024;
const GRAPHICS_PREFIX: u64 = 64 * 1024;
// Base64 and framing around the existing raw-image allowance are bounded too.
const GRAPHICS_BYTES: u64 = (super::IMAGE_BYTES as u64).div_ceil(3) * 4 + REPLAY_BYTES;

pub(super) fn replay(file: &mut File, size: u64) -> io::Result<bool> {
    if size <= REPLAY_BYTES {
        return Ok(true);
    }
    if size > GRAPHICS_BYTES {
        return Ok(false);
    }
    let prefix = range(file, 0, GRAPHICS_PREFIX)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(memchr::memmem::find(&prefix, b"\x1b]1337;File=").is_some()
        || memchr::memmem::find(&prefix, b"\x1b_G").is_some())
}

/// The start and the end of a capture too large to replay, as much of each
/// as `allowance` shows of a program's output.
pub(super) fn read(file: &mut File, log: &Path, size: u64, allowance: Allowance) -> io::Result<OutputWindow> {
    let (head_bytes, tail_bytes) = (bytes(allowance.head) as u64, bytes(allowance.tail) as u64);
    let mut head = range(file, 0, head_bytes)?;
    let mut tail_from = size - tail_bytes;
    let tail = range(file, tail_from, tail_bytes)?;
    // Prefer complete raw rows at the cuts, so a partial multibyte character
    // does not change the code-page choice for an otherwise complete row.
    if let Some(end) = memchr::memrchr(b'\n', &head) {
        head.truncate(end + 1);
    }
    // A last line longer than the tail is kept as its end.
    let tail = match memchr::memchr(b'\n', &tail) {
        Some(end) if end + 1 < tail.len() => {
            tail_from += (end + 1) as u64;
            &tail[end + 1..]
        }
        _ => &tail[..],
    };
    let head_bytes = head.len() as u64;
    let mut window = decoded(&head, log, allowance.image_bytes)?;
    let end = decoded(tail, log, allowance.image_bytes)?;
    window.bytes = size;
    window.lines = 0;
    window.sampled = Some(OutputSample { head_bytes, tail_from });
    window.pieces.push(OutputPiece::Unreadable {
        line: 0,
        reason: format!(
            "raw bytes {head_bytes}-{tail_from} were not scanned; line counts, graphics and command failure markers were not fully read; terminal state at the cuts is unknown; complete output: {}",
            log.display()
        ),
    });
    window.pieces.extend(end.pieces);
    for legacy in end.legacy {
        if let Some(kept) = window.legacy.iter_mut().find(|kept| kept.encoding == legacy.encoding) {
            kept.lines += legacy.lines;
        } else {
            window.legacy.push(legacy);
        }
    }
    window.escaped_lines += end.escaped_lines;
    window.failed.extend(end.failed);
    Ok(window)
}

fn decoded(bytes: &[u8], log: &Path, image_most: usize) -> io::Result<OutputWindow> {
    let mut lines = super::Lines::new(bytes);
    let mut assembly = super::Assembly::new(image_most);
    while let Some(line) = lines.next_line()? {
        assembly.whole(&line)?;
    }
    let mut window = assembly.finish(log, bytes.len() as u64, 0);
    window.failed = lines.failed().to_vec();
    for piece in &mut window.pieces {
        match piece {
            OutputPiece::Text { first_line, .. } | OutputPiece::Omitted { first_line, .. } => *first_line = 0,
            OutputPiece::PartOfLine { line, .. } | OutputPiece::Unreadable { line, .. } => *line = 0,
            OutputPiece::Image { .. } => {}
        }
    }
    Ok(window)
}

fn range(file: &mut File, from: u64, size: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}
