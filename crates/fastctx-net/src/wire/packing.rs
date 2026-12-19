//! Independent frames keep backpressure, cancellation and interleaving at
//! the same boundaries as the plain protocol. A JSON object cannot begin
//! with a zstd frame's magic number.

use super::MAX_CONTROL_FRAME;
use std::borrow::Cow;

const MINIMUM: usize = 4096;

/// Pack an already bounded frame for a reader that opted in. The fast
/// compression level keeps reconnect work small on the hub's workers.
pub fn pack_control(plain: Vec<u8>) -> Vec<u8> {
    if !(MINIMUM..=MAX_CONTROL_FRAME).contains(&plain.len()) {
        return plain;
    }
    match zstd::bulk::compress(&plain, 1) {
        Ok(mut bytes) if bytes.len() <= plain.len() - plain.len() / 8 => {
            bytes.shrink_to_fit();
            bytes
        }
        _ => plain,
    }
}

/// Accept plain frames from every release and enforce the plain length
/// limit before reserving space for a negotiated compressed frame.
pub fn unpack_control(bytes: &[u8]) -> Result<Cow<'_, [u8]>, String> {
    if !bytes.starts_with(&zstd::zstd_safe::MAGICNUMBER.to_le_bytes()) {
        return Ok(Cow::Borrowed(bytes));
    }
    let size = zstd::zstd_safe::get_frame_content_size(bytes)
        .ok()
        .flatten()
        .filter(|&n| n <= MAX_CONTROL_FRAME as u64)
        .ok_or("invalid uncompressed control frame size")?;
    crate::data::runs::unpack(bytes, size).map(Cow::Owned)
}
