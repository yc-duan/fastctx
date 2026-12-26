//! Small PCM WAVE reader for lossless voice and Sound files on hosts
//! without FFmpeg. Unsupported encodings still use the ordinary codec path.

use super::{
    probe::{Movie, Seek as MovieSeek},
    sample,
    window::Window,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_platform::file_read::Snapshot;
use fastctx_types::media::{Page, Selection};
use std::io::{self, Read, Seek, SeekFrom};

mod rate;

pub struct Pcm {
    pub offset: u64,
    pub frames: u64,
    pub channels: u64,
    pub hz: u64,
}

/// Return only a bounded, interleaved 16-bit PCM stream. The data need not
/// follow the format header immediately (encoders often insert metadata).
pub fn layout(reader: &mut (impl Read + Seek), size: u64) -> io::Result<Option<Pcm>> {
    let mut header = [0; 12];
    reader.read_exact(&mut header)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Ok(None);
    }
    let mut position = 12;
    let mut format = None;
    for _ in 0..4096 {
        if position + 8 > size {
            break;
        }
        reader.seek(SeekFrom::Start(position))?;
        let mut chunk = [0; 8];
        reader.read_exact(&mut chunk)?;
        let length = u64::from(u32::from_le_bytes(chunk[4..].try_into().unwrap()));
        let data = position + 8;
        if data + length > size {
            return Ok(None);
        }
        match &chunk[..4] {
            b"fmt " if length >= 16 => {
                let mut fmt = [0; 16];
                reader.read_exact(&mut fmt)?;
                let field = |i| u64::from(u16::from_le_bytes([fmt[i], fmt[i + 1]]));
                let hz = u64::from(u32::from_le_bytes(fmt[4..8].try_into().unwrap()));
                let channels = field(2);
                // High-rate PCM is often wrapped in WAVEFORMATEXTENSIBLE.
                // The subformat GUID distinguishes it from floating point.
                let integer = if field(0) == 0xfffe && length >= 40 {
                    let mut extra = [0; 24];
                    reader.read_exact(&mut extra)?;
                    u16::from_le_bytes([extra[0], extra[1]]) >= 22
                        && extra[2..4] == [16, 0]
                        && extra[8..] == [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
                } else {
                    field(0) == 1
                };
                if !integer
                    || field(14) != 16
                    || !(1..=2).contains(&channels)
                    || field(12) != channels * 2
                    || !(8_000..=96_000).contains(&hz)
                {
                    return Ok(None);
                }
                format = Some((channels, hz));
            }
            b"data" if length > 0 => {
                let Some((channels, hz)) = format else { return Ok(None) };
                if length % (channels * 2) != 0 {
                    return Ok(None);
                }
                return Ok(Some(Pcm { offset: data, frames: length / (channels * 2), channels, hz }));
            }
            _ => {}
        }
        position = data + length + length % 2;
    }
    Ok(None)
}

pub(super) fn read(
    mut reader: impl Read + Seek,
    stamp: &Snapshot,
    options: Selection,
    accepts: Option<bool>,
) -> Result<Option<Page>, String> {
    let Some(pcm) = layout(&mut reader, stamp.size).map_err(|e| e.to_string())? else { return Ok(None) };
    let movie = Movie {
        duration: (pcm.frames * 1_000_000).div_ceil(pcm.hz),
        origin: 0,
        video: None,
        width: None,
        height: None,
        fps: None,
        audio: Some(0),
        seek: MovieSeek::Indexed,
    };
    let window = Window::select(&movie, stamp, options, accepts)?;
    let wav = if window.audio.is_some() {
        let samples = rate::interval(&mut reader, &pcm, &window).map_err(|e| e.to_string())?;
        (!samples.is_empty()).then(|| STANDARD.encode(sample::wave(samples, window.rate)))
    } else {
        None
    };
    Ok(Some(Page {
        duration_us: movie.duration,
        width: None,
        height: None,
        source_fps: None,
        has_audio: true,
        model_accepts_audio: accepts,
        window_us: [window.at, window.until],
        frames: Vec::new(),
        wav,
        next_cursor: (window.until < window.end).then(|| window.cursor(window.until)),
    }))
}
