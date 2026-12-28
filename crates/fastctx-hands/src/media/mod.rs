//! Bounded local playback for a Codex media request. Only a regular file
//! can be opened. There is no URL, shell, or intermediate recording.

mod animation;
mod codec;
mod frame_clock;
mod native;
mod wav;
pub use wav::layout as pcm_layout;
mod probe;
mod sample;
mod window;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_platform::file_read::{self, Snapshot};
use fastctx_types::media::{Frame, Page, Selection};
use std::path::{Path, PathBuf};
use std::time::Duration;

async fn inspect(path: PathBuf) -> Result<(Snapshot, std::fs::File), String> {
    fastctx_platform::task::blocking(move || {
        let file = file_read::open(&path).map_err(|e| format!("opening the recording: {e}"))?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("the media must be an ordinary file".into());
        }
        let stamp = file_read::snapshot(&file, &meta).map_err(|e| e.to_string())?;
        Ok((stamp, file))
    })
    .await
}

/// Decode one selection. For a delivered file, the verified receipt also
/// has to describe the same file observed before and after decoding.
pub async fn read(
    path: PathBuf,
    expected: Option<Snapshot>,
    selection: Selection,
    accepts_audio: Option<bool>,
) -> Result<Page, String> {
    if !path.is_absolute() {
        return Err("give the absolute path on the named computer".into());
    }
    let (before, file) = inspect(path.clone()).await?;
    if expected.is_some_and(|s| s != before) {
        return Err("the uploaded original changed".into());
    }
    let decode = async {
        let stamp = before.clone();
        let options = selection.clone();
        let picture = native::read(file, stamp, options, accepts_audio).await?;
        match picture {
            Some(value) => Ok(value),
            None => page(&path, &before, selection, accepts_audio).await,
        }
    };
    let result = tokio::time::timeout(Duration::from_secs(85), decode)
        .await
        .map_err(|_| "decoding this selection took too long; try a shorter interval")??;
    if inspect(path).await?.0 != before {
        return Err("the recording changed during the read; start again".into());
    }
    Ok(result)
}

async fn page(
    path: &Path,
    before: &Snapshot,
    selection: Selection,
    accepts_audio: Option<bool>,
) -> Result<Page, String> {
    let movie = probe::probe(path).await?;
    let window = window::Window::select(&movie, before, selection, accepts_audio)?;
    let mut until = window.until;
    let mut frames = Vec::new();
    if let Some(track) = window.video {
        let mut bytes = 0;
        let mut last = None;
        for &at in &window.samples {
            if at >= until {
                break;
            }
            let Some((time, jpeg)) = sample::frame(path, track, at, &window.scale, &movie).await? else { break };
            if time >= until {
                break;
            }
            if time >= window.at && last.is_none_or(|t| time > t) {
                if bytes + jpeg.len() > sample::PICTURES {
                    until = at;
                    break;
                }
                if window.audio.is_some() {
                    // The WAV and the JPEGs share one MCP line. Bound the
                    // remaining mono PCM by the actual frame sizes, leaving
                    // room for its header, rounding and per-block padding.
                    let room = crate::run::batch::ENCODED / 4 * 3 - 4096 - bytes - jpeg.len();
                    let span = (room as u64 / 2) * 1_000_000 / u64::from(window.rate);
                    let end = until.min(window.at.saturating_add(span));
                    if at >= end || time >= end {
                        until = if at > window.at { at } else { end };
                        break;
                    }
                    until = end;
                }
                bytes += jpeg.len();
                frames.push(Frame { timestamp_us: time, jpeg: STANDARD.encode(jpeg) });
                last = Some(time);
            }
        }
    }
    let wav = match window.audio {
        Some(track) => {
            sample::sound(path, track, window.at, until - window.at, window.rate).await?.map(|w| STANDARD.encode(w))
        }
        None => None,
    };
    Ok(Page {
        duration_us: movie.duration,
        width: movie.width,
        height: movie.height,
        source_fps: movie.fps.and_then(serde_json::Number::from_f64),
        has_audio: movie.audio.is_some(),
        window_us: [window.at, until],
        frames,
        wav,
        model_accepts_audio: accepts_audio,
        next_cursor: (until < window.end).then(|| window.cursor(until)),
    })
}
