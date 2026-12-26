//! Return only the requested interval. Read frame times from the frame
//! actually encoded, which can differ from the seek point on VFR sources.

use super::{
    codec,
    probe::{Movie, Seek},
    window::Scale,
};
use std::path::Path;

pub(super) const PICTURES: usize = 3 * 1024 * 1024;
pub(super) const AUDIO_US: u64 = 45_000_000;

pub(super) async fn frame(
    path: &Path,
    track: u32,
    at: u64,
    scale: &Scale,
    movie: &Movie,
) -> Result<Option<(u64, Vec<u8>)>, String> {
    // A transport-stream seek can land on a packet after the preceding
    // keyframe. Decode a preroll and trim in the same clock we report.
    let seek = match movie.seek {
        Seek::Indexed => at,
        Seek::Transport => at.saturating_sub(5_000_000),
        Seek::Sequential => 0,
    };
    let mut cmd = codec::seek(path, seek, true);
    let target = movie.origin.saturating_add_unsigned(at);
    let scale = format!("settb=AVTB,trim=start_pts={target},{},format=yuvj420p,showinfo", scale.filter());
    cmd.args([
        "-map",
        &format!("0:{track}"),
        "-frames:v",
        "1",
        "-vf",
        &scale,
        "-c:v",
        "mjpeg",
        "-threads",
        "2",
        "-q:v",
        "4",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
    let (jpeg, log) = codec::run(cmd, PICTURES).await?;
    if jpeg.is_empty() {
        return Ok(None);
    }
    let time = log
        .lines()
        .filter(|s| s.contains("Parsed_showinfo_"))
        .find_map(|s| s.split_once(" pts:")?.1.split_whitespace().next()?.parse::<i64>().ok())
        .ok_or("ffmpeg did not report a presentation timestamp for this frame")?;
    // Subtract after rescaling. Offsetting in the stream time base can
    // round a frame across the edge of a requested window.
    Ok(Some((time.saturating_sub(movie.origin).max(0) as u64, jpeg)))
}

pub(super) async fn sound(
    path: &Path,
    track: u32,
    start: u64,
    duration: u64,
    rate: u32,
) -> Result<Option<Vec<u8>>, String> {
    // MP3 frames can depend on bytes in earlier frames. Warm the decoder
    // before trimming. A whole-second seek also aligns the resampler with
    // the file's sample grid, including at a fractional page boundary.
    let seek = (start / 1_000_000).saturating_sub(1) * 1_000_000;
    let mut cmd = codec::seek(path, seek, false);
    cmd.args([
        "-map",
        &format!("0:{track}"),
        "-ss",
        &format!("{}us", start - seek),
        "-t",
        &format!("{duration}us"),
        "-vn",
        "-af",
        &format!("aresample={rate}:async=1:first_pts=0"),
        "-ac",
        "1",
        "-ar",
        &rate.to_string(),
        "-f",
        "s16le",
        "pipe:1",
    ]);
    let limit = ((AUDIO_US * u64::from(rate) / 1_000_000) as usize + 1) * 2;
    let (pcm, _) = codec::run(cmd, limit).await?;
    if pcm.is_empty() {
        return Ok(None);
    }
    Ok(Some(wave(pcm, rate)))
}

pub(super) fn wave(pcm: Vec<u8>, rate: u32) -> Vec<u8> {
    // A non-seekable WAV muxer cannot fill in the final sizes. The
    // bounded PCM block lets us write a complete, seekable WAV instead.
    let len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(pcm.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(len + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&len.to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav
}
