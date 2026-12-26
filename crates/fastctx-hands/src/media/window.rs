//! A page advances in source time. Frames and sound share the boundary,
//! even when the byte budget fills before the requested interval ends.

use super::{probe::Movie, sample::AUDIO_US};
use fastctx_platform::file_read::Snapshot;
use fastctx_types::media::{Modality, Quality, Resolution, Selection};
use serde_json::Number;
use sha2::{Digest as _, Sha256};

pub(super) const PER_PAGE: u64 = 8;

pub(super) enum Scale {
    Fit(u32, u32),
    Exact(u32, u32),
}

impl Scale {
    pub fn filter(&self) -> String {
        match self {
            Self::Fit(w, h) => format!("scale=w='min({w},iw)':h='min({h},ih)':force_original_aspect_ratio=decrease"),
            Self::Exact(w, h) => format!("scale={w}:{h},setsar=1"),
        }
    }
}

pub(super) struct Window {
    pub at: u64,
    pub end: u64,
    pub until: u64,
    pub samples: Vec<u64>,
    pub video: Option<u32>,
    pub audio: Option<u32>,
    pub scale: Scale,
    pub rate: u32,
    key: String,
}

fn seconds(value: &Number) -> Result<u64, String> {
    let seconds = value.as_f64().ok_or("expected a time in seconds")?;
    if !seconds.is_finite() || seconds < 0. || seconds > (u64::MAX / 1_000_000) as f64 {
        return Err("use a nonnegative time in seconds".into());
    }
    Ok((seconds * 1e6).round() as u64)
}

impl Window {
    pub fn select(
        movie: &Movie,
        stamp: &Snapshot,
        mut options: Selection,
        accepts_audio: Option<bool>,
    ) -> Result<Self, String> {
        let start = options.start.as_ref().map(seconds).transpose()?.unwrap_or(0);
        let end = options.end.as_ref().map(seconds).transpose()?.unwrap_or(movie.duration).min(movie.duration);
        if start >= end {
            return Err(format!(
                "choose start before end and before the recording ends ({:.6} seconds)",
                movie.duration as f64 / 1e6
            ));
        }
        if options.modalities.as_ref().is_some_and(|m| m.len() > 2 || (m.len() == 2 && m[0] == m[1])) {
            return Err("select each modality at most once".into());
        }
        let frames = options.modalities.as_ref().map_or(movie.video.is_some(), |m| m.contains(&Modality::Frames));
        let sound = options.modalities.as_ref().map_or(movie.video.is_none(), |m| m.contains(&Modality::Audio));
        let video = movie.video.filter(|_| frames);
        if sound && movie.audio.is_some() && accepts_audio == Some(false) && video.is_none() {
            return Err("the current Codex model does not accept audio; select one with audio input".into());
        }
        let audio = movie.audio.filter(|_| sound && accepts_audio != Some(false));
        if video.is_none() && audio.is_none() && (frames || sound) {
            return Err(if frames {
                "this file has no video track; request audio"
            } else {
                "this file has no audio track"
            }
            .into());
        }
        let (scale, rate) = match options.resolution.unwrap_or(Resolution::Quality(Quality::Medium)) {
            Resolution::Quality(quality) => {
                let edge = match quality {
                    Quality::Low => 480,
                    Quality::Medium => 800,
                    Quality::High => 1600,
                };
                (Scale::Fit(edge, edge), if quality == Quality::High { 48_000 } else { 24_000 })
            }
            Resolution::Pixels(short @ 64..=2048) => {
                let (w, h) = if movie.width < movie.height { (short, 3072) } else { (3072, short) };
                (Scale::Fit(w.into(), h.into()), 24_000)
            }
            Resolution::Exact { width: width @ 1..=2048, height: height @ 1..=2048 } => {
                (Scale::Exact(width.into(), height.into()), 24_000)
            }
            _ => return Err("choose a short side between 64 and 2048 pixels or width and height up to 2048".into()),
        };
        let span = if audio.is_some() { AUDIO_US } else { u64::MAX };
        let step = match options.fps.as_ref().and_then(Number::as_f64) {
            None => (span.min(end - start) as f64 / PER_PAGE as f64).max(1.),
            Some(fps) if fps > 0. && fps <= 30. => (1e6 / fps).min(u64::MAX as f64),
            _ => return Err("fps must be greater than zero and at most 30".into()),
        };
        let cursor = options.cursor.take();
        let key = format!(
            "{}:{}",
            stamp.fingerprint(),
            serde_json::to_string(&(audio, &options)).map_err(|e| e.to_string())?
        );
        let mut window = Self { at: start, end, until: end, samples: Vec::new(), video, audio, scale, rate, key };
        if let Some(cursor) = cursor {
            let next = cursor.split_once('-').and_then(|(at, _)| at.parse::<u64>().ok());
            window.at = next
                .filter(|&at| at > start && at < end && window.cursor(at) == cursor)
                .ok_or("the file or selection changed; repeat the original arguments or start without a cursor")?;
        }
        window.until = end.min(window.at.saturating_add(span));
        if video.is_some() {
            // Derive every timestamp from the original start. Adding a
            // rounded interval repeatedly would leave a spurious extra
            // page, e.g. eight seconds sampled at three frames per second.
            let sample_at = |i: u64| start.saturating_add((i as f64 * step).round() as u64);
            let mut first = ((window.at - start) as f64 / step).floor() as u64;
            if sample_at(first) < window.at {
                first += 1;
            }
            window.until = window.until.min(sample_at(first + PER_PAGE));
            window.samples = (first..first + PER_PAGE).map(sample_at).take_while(|&t| t < window.until).collect();
        }
        Ok(window)
    }

    pub fn cursor(&self, at: u64) -> String {
        let hash = format!("{:x}", Sha256::digest(format!("{}:{at}", self.key)));
        format!("{at}-{}", &hash[..24])
    }
}
