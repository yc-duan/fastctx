//! A compact, non-playable envelope for the Sound card. It is optional:
//! a different encoding can still be played or saved without this preview.

use fastctx_types::{attachments::Attachment, session::generated::Wave};
use std::io::Read;

const BARS: usize = 96;

pub(super) fn preview(attachment: &Attachment) -> Option<Wave> {
    let mut source = fastctx_platform::file_read::open(std::path::Path::new(&attachment.path)).ok()?;
    let layout = fastctx_hands::media::pcm_layout(&mut source, attachment.file.size).ok()??;
    let (hz, channels) = (layout.hz, layout.channels);
    let samples = layout.frames * channels;
    let bytes = samples * 2;
    if bytes > 64 * 1024 * 1024 {
        return None;
    }
    // The layout reader leaves the file at the first sample.
    let mut buffer = [0u8; 32768];
    let mut peaks = [0u16; BARS];
    let mut index = 0;
    for (bar, peak) in peaks.iter_mut().enumerate() {
        let end = (bar as u64 + 1) * samples / BARS as u64;
        while index < end {
            let n = (end - index).min(buffer.len() as u64 / 2) as usize;
            source.read_exact(&mut buffer[..n * 2]).ok()?;
            for sample in buffer[..n * 2].chunks_exact(2) {
                *peak = (*peak).max(i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs());
            }
            index += n as u64;
        }
    }
    let maximum = f64::from(*peaks.iter().max()?).max(1.0);
    let peaks = peaks.iter().map(|&p| (255.0 * (f64::from(p) / maximum).sqrt()).round() as u8).collect();
    Some(Wave { ms: (samples * 1000) / channels / hz, peaks })
}
