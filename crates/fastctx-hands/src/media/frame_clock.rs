//! Inspect frame delays without decompressing pixels. Durations describe
//! one pass, not the number of times a player might loop the animation.

use image::{ImageFormat, metadata::Orientation};
use std::io::{self, BufReader, Read, Seek};
use std::time::Instant;

const MAX_FRAMES: usize = 250_000;

pub(super) struct Timeline {
    pub ends: Vec<u64>,
    pub orientation: Option<Orientation>,
}

fn dimensions(width: u32, height: u32) -> io::Result<()> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_777_216 {
        return Err(io::Error::other("an animation frame exceeds the canvas limit"));
    }
    Ok(())
}

pub(super) fn read(
    reader: &mut BufReader<impl Read + Seek>,
    format: ImageFormat,
    size: u64,
    deadline: Instant,
) -> io::Result<Timeline> {
    let mut orientation = None;
    let mut ends = Vec::new();
    let mut elapsed = 0.;
    let mut push = |delay_us: f64| -> io::Result<()> {
        if ends.len() >= MAX_FRAMES || Instant::now() >= deadline {
            return Err(io::Error::other("too many animation frames to sample"));
        }
        // Untimed frames are common in screen captures. Give them a
        // visible dwell instead of collapsing all their timestamps to 0.
        elapsed += if delay_us > 0. { delay_us } else { 100_000. };
        ends.push(elapsed.round() as u64);
        Ok(())
    };
    match format {
        ImageFormat::Gif => {
            let mut options = gif::DecodeOptions::new();
            options.skip_frame_decoding(true);
            let mut decoder = options.read_info(&mut *reader).map_err(io::Error::other)?;
            while let Some(frame) = decoder.next_frame_info().map_err(io::Error::other)? {
                dimensions(frame.width.into(), frame.height.into())?;
                push(f64::from(frame.delay) * 10_000.)?;
            }
            if ends.is_empty() {
                return Err(io::Error::other("no GIF frames"));
            }
        }
        ImageFormat::Png | ImageFormat::WebP => {
            let webp = format == ImageFormat::WebP;
            let mut pos = if webp { 12 } else { 8 };
            reader.seek_relative(pos)?;
            while (pos as u64) < size {
                let mut header = [0; 8];
                reader.read_exact(&mut header)?;
                let (tag, len) = if webp {
                    (&header[..4], u32::from_le_bytes(header[4..].try_into().unwrap()))
                } else {
                    (&header[4..], u32::from_be_bytes(header[..4].try_into().unwrap()))
                };
                let skip = i64::from(len) + if webp { i64::from(len % 2) } else { 4 };
                pos += 8 + skip;
                if pos as u64 > size || Instant::now() >= deadline {
                    return Err(io::Error::other("incomplete animation or too many chunks"));
                }
                let read = match tag {
                    b"fcTL" if !webp && len == 26 => {
                        let mut control = [0; 24];
                        reader.read_exact(&mut control)?;
                        dimensions(
                            u32::from_be_bytes(control[4..8].try_into().unwrap()),
                            u32::from_be_bytes(control[8..12].try_into().unwrap()),
                        )?;
                        let n = u16::from_be_bytes([control[20], control[21]]);
                        let d = u16::from_be_bytes([control[22], control[23]]);
                        push(f64::from(n) * 1e6 / if d == 0 { 100. } else { f64::from(d) })?;
                        24
                    }
                    b"ANMF" if webp && len >= 16 => {
                        let mut control = [0; 16];
                        reader.read_exact(&mut control)?;
                        let le24 = |i| u32::from_le_bytes([control[i], control[i + 1], control[i + 2], 0]);
                        dimensions(1 + le24(6), 1 + le24(9))?;
                        let ms = le24(12);
                        push(f64::from(ms) * 1000.)?;
                        16
                    }
                    // Some WebP encoders retain the six-byte JPEG EXIF
                    // preamble. Orientation only needs the first IFD.
                    b"EXIF" if webp && orientation.is_none() => {
                        let mut chunk = vec![0; len.min(64 * 1024) as usize];
                        reader.read_exact(&mut chunk)?;
                        orientation = Orientation::from_exif_chunk(chunk.strip_prefix(b"Exif\0\0").unwrap_or(&chunk));
                        chunk.len() as i64
                    }
                    b"IEND" if !webp => break,
                    _ => 0,
                };
                reader.seek_relative(skip - read)?;
            }
        }
        _ => {}
    }
    reader.rewind()?;
    Ok(Timeline { ends, orientation })
}
