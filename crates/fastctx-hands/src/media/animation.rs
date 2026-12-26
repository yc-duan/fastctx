//! Sample the composited canvas, including frames that only update a
//! rectangle of it. Searching from a keyframe is not valid for these files.

use super::native::Input;
use super::{
    frame_clock,
    probe::Movie,
    sample::PICTURES,
    window::{PER_PAGE, Scale, Window},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_platform::file_read::Snapshot;
use fastctx_types::media::{Frame, Page, Selection};
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits,
    codecs::{gif::GifDecoder, jpeg::JpegEncoder, png::PngDecoder, webp::WebPDecoder},
};
use std::io::{BufRead, BufReader, Seek};
use std::time::Instant;

pub(super) fn read(
    mut reader: BufReader<Input>,
    stamp: &Snapshot,
    options: Selection,
    accepts_audio: Option<bool>,
    deadline: Instant,
) -> Result<Option<Page>, String> {
    let format = match image::guess_format(reader.fill_buf().map_err(|e| e.to_string())?) {
        Ok(f @ (ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Png | ImageFormat::Jpeg)) => f,
        _ => return Ok(None),
    };
    let frame_clock::Timeline { ends, orientation: webp_orientation } =
        frame_clock::read(&mut reader, format, stamp.size, deadline)
            .map_err(|e| format!("reading the animation timeline: {e}"))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(192 << 20);
    let mut source = ImageReader::with_format(&mut reader, format);
    source.limits(limits.clone());
    let mut decoder = source.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_777_216 {
        return Err("the picture exceeds the animation canvas limit (16 megapixels)".into());
    }
    let still = ends.len() <= 1;
    let orientation = if format == ImageFormat::WebP { webp_orientation } else { decoder.orientation().ok() };
    let mut dims = (width, height);
    use image::metadata::Orientation::*;
    if matches!(orientation, Some(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)) {
        dims = (height, width);
    }
    // A still is one instant, not a recording of an invented length.
    let duration = if still { 0 } else { ends[ends.len() - 1] };
    let movie = Movie {
        duration: duration.max(1),
        origin: 0,
        video: Some(0),
        width: Some(dims.0),
        height: Some(dims.1),
        fps: (!still).then(|| ends.len() as f64 * 1e6 / duration as f64),
        audio: None,
        seek: super::probe::Seek::Indexed,
    };
    let start = options.start.as_ref().and_then(|n| n.as_f64()).unwrap_or_default();
    let fps = options.fps.as_ref().and_then(|n| n.as_f64());
    let window = Window::select(&movie, stamp, options, accepts_audio)?;
    let mut frames = Vec::new();
    let mut until = window.end;
    if window.video.is_some() {
        // An APNG poster may not be part of its animation, even if it
        // contains only one timed frame.
        if still && (format != ImageFormat::Png || ends.is_empty()) {
            let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
            if let Some(turn) = orientation {
                image.apply_orientation(turn);
            }
            let jpeg = encode(image, &window.scale)?;
            frames.push(Frame { timestamp_us: 0, jpeg: STANDARD.encode(jpeg) });
        } else {
            drop(decoder);
            reader.rewind().map_err(|e| e.to_string())?;
            let mut source = animation(reader, format, limits).map_err(|e| e.to_string())?;
            let mut bytes = 0;
            let mut current = 0;
            for (index, at) in select(&ends, &window, (start * 1e6).round() as u64, fps) {
                if frames.len() == PER_PAGE as usize {
                    until = at;
                    break;
                }
                let mut image = loop {
                    if Instant::now() >= deadline {
                        return Err("decoding this animation took too long".into());
                    }
                    let frame = source.next().ok_or("incomplete animation")?.map_err(|e| e.to_string())?;
                    current += 1;
                    if current > index {
                        break DynamicImage::ImageRgba8(frame.into_buffer());
                    }
                };
                if let Some(turn) = orientation {
                    image.apply_orientation(turn);
                }
                let jpeg = encode(image, &window.scale)?;
                bytes += jpeg.len();
                if bytes > PICTURES {
                    until = at;
                    break;
                }
                let pts = if index > 0 { ends[index - 1] } else { 0 };
                frames.push(Frame { timestamp_us: pts, jpeg: STANDARD.encode(jpeg) });
            }
        }
    }
    Ok(Some(Page {
        duration_us: duration,
        width: movie.width,
        height: movie.height,
        source_fps: movie.fps.and_then(serde_json::Number::from_f64),
        has_audio: false,
        window_us: [window.at, until.min(duration)],
        frames,
        wav: None,
        model_accepts_audio: accepts_audio,
        next_cursor: (until < window.end).then(|| window.cursor(until)),
    }))
}

fn animation(
    reader: BufReader<Input>,
    format: ImageFormat,
    limits: Limits,
) -> image::ImageResult<image::Frames<'static>> {
    Ok(match format {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(reader)?;
            decoder.set_limits(limits)?;
            decoder.into_frames()
        }
        ImageFormat::Png => PngDecoder::with_limits(reader, limits)?.apng()?.into_frames(),
        ImageFormat::WebP => {
            let mut decoder = WebPDecoder::new(reader)?;
            decoder.set_limits(limits)?;
            decoder.into_frames()
        }
        _ => unreachable!("only animated formats have frame delays"),
    })
}

/// Select at most a page and a lookahead. A long hold can contain many
/// sample instants; emit its frame once, even across a cursor boundary.
fn select(ends: &[u64], window: &Window, start: u64, fps: Option<f64>) -> Vec<(usize, u64)> {
    let first = ends.partition_point(|&end| end <= start);
    let last = ends.partition_point(|&end| end < window.end).min(ends.len() - 1);
    let mut chosen = Vec::new();
    let mut take = |index: usize, at: u64| {
        if at >= window.at && at < window.end {
            chosen.push((index, at));
        }
        chosen.len() > PER_PAGE as usize
    };
    if let Some(fps) = fps {
        let step = (1e6 / fps).min(u64::MAX as f64);
        for (index, &end) in ends.iter().enumerate().take(last + 1).skip(first) {
            let from = if index == first { start } else { ends[index - 1] };
            let sample = ((from - start) as f64 / step).round();
            let time = |n: f64| start.saturating_add((n * step).round() as u64);
            let at = if time(sample) < from { time(sample + 1.) } else { time(sample) };
            if at < end && take(index, at) {
                break;
            }
        }
    } else {
        let count = (last - first + 1).min(PER_PAGE as usize);
        let mut next = first;
        for i in 0..count {
            let target =
                start + ((window.end - start - 1) as u128 * i as u128 / count.saturating_sub(1).max(1) as u128) as u64;
            let index = ends.partition_point(|&end| end <= target).clamp(next, last + 1 - (count - i));
            take(index, if index == first { start } else { ends[index - 1] });
            next = index + 1;
        }
    }
    chosen
}

fn encode(image: DynamicImage, scale: &Scale) -> Result<Vec<u8>, String> {
    let reduced = match *scale {
        Scale::Fit(w, h) if image.width() > w || image.height() > h => image.thumbnail(w, h),
        Scale::Exact(w, h) => image.thumbnail_exact(w, h),
        _ => image,
    };
    let pixels = crate::image::fit::flattened(&reduced);
    let mut bytes = Vec::new();
    for quality in [88, 72, 50, 32] {
        bytes.clear();
        JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&pixels).map_err(|e| e.to_string())?;
        if bytes.len() <= PICTURES {
            return Ok(bytes);
        }
    }
    Err("the frame is too large; request a lower resolution".into())
}
