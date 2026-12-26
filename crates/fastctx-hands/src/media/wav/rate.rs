//! Convert existing PCM samples to the model's mono sample grid. Read the
//! filter overlap on both sides of a page; adjacent reads then concatenate
//! exactly, even if the start time is not a whole number of samples.

use super::{Pcm, Window};
use std::io::{self, Read, Seek, SeekFrom};

const RADIUS: usize = 24;
const TAPS: usize = 2 * RADIUS;
const PHASES: usize = 128;

fn kernel(source: u64, target: u64) -> Vec<[f32; TAPS]> {
    let cutoff = (target as f64 / source as f64).min(1.0) * 0.96;
    (0..PHASES)
        .map(|phase| {
            let mut taps = [0.; TAPS];
            let mut weight = 0.;
            for (i, tap) in taps.iter_mut().enumerate() {
                let distance = i as f64 - (RADIUS - 1) as f64 - phase as f64 / PHASES as f64;
                let angle = std::f64::consts::PI * distance;
                let lowpass = if angle == 0. { cutoff } else { (angle * cutoff).sin() / angle };
                let window = 0.5 + 0.5 * (angle / RADIUS as f64).cos();
                *tap = (lowpass * window) as f32;
                weight += *tap;
            }
            for tap in &mut taps {
                *tap /= weight;
            }
            taps
        })
        .collect()
}

pub(super) fn interval(reader: &mut (impl Read + Seek), pcm: &Pcm, window: &Window) -> io::Result<Vec<u8>> {
    let rate = u64::from(window.rate);
    let length = (pcm.frames * rate).div_ceil(pcm.hz);
    let edge = |us: u64| (us * rate).div_ceil(1_000_000).min(length);
    let start = edge(window.at);
    let end = edge(window.until);
    if start >= end {
        return Ok(Vec::new());
    }
    let first = (start * pcm.hz / rate).saturating_sub(RADIUS as u64);
    let last = ((end * pcm.hz).div_ceil(rate) + RADIUS as u64).min(pcm.frames);
    let stride = pcm.channels * 2;
    reader.seek(SeekFrom::Start(pcm.offset + first * stride))?;
    let mut mono = Vec::with_capacity((last - first) as usize + TAPS);
    let mut remaining = (last - first) * stride;
    let mut buffer = [0; 32768];
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        reader.read_exact(&mut buffer[..n])?;
        for frame in buffer[..n].chunks_exact(stride as usize) {
            let left = f32::from(i16::from_le_bytes([frame[0], frame[1]]));
            let sample = if pcm.channels == 1 {
                left
            } else {
                (left + f32::from(i16::from_le_bytes([frame[2], frame[3]]))) / 2.
            };
            if mono.is_empty() {
                mono.resize(RADIUS - 1, sample);
            }
            mono.push(sample);
        }
        remaining -= n as u64;
    }
    mono.resize(mono.len() + RADIUS, *mono.last().unwrap());
    let mut output = Vec::with_capacity(((end - start) * 2) as usize);
    let filter = (rate != pcm.hz).then(|| kernel(pcm.hz, rate));
    for n in start..end {
        let pos = n * pcm.hz;
        let index = (pos / rate - first) as usize;
        let value = if let Some(filter) = &filter {
            let phase = ((pos % rate) * PHASES as u64 / rate) as usize;
            mono[index..index + TAPS].iter().zip(&filter[phase]).map(|(x, w)| x * w).sum::<f32>()
        } else {
            mono[index + RADIUS - 1]
        };
        output.extend_from_slice(&(value.round() as i16).to_le_bytes());
    }
    Ok(output)
}
