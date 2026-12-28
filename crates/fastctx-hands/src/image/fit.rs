//! Images made fit for a model before they are given to it: the long side at
//! most `LONG_SIDE` pixels, as Claude Code scales an image before it sends
//! it to its API, and the encoded image within the bytes its host shows its
//! model (`crate::run::allowance`), at most `GIVEN_MOST`. A host reads a
//! tool's whole answer as one line, and Claude Code drops an MCP server whose
//! line passes 16 MiB, so the images of one answer also stay within
//! `ANSWER_MOST` bytes together (`world-view.md`, 图片怎样回到模型眼前).

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, Limits, RgbImage};
use std::io::Cursor;

/// The longest side an image is given at.
pub const LONG_SIDE: u32 = 2000;

/// The bytes past which an image is not given as it is, but encoded again
/// in what takes the least: a photograph or a game's picture as a PNG is
/// several times what it is as a JPEG, while a screenshot of text stays
/// small as a PNG, and keeps its sharp edges so.
pub const PREFERRED: usize = 1024 * 1024;

/// The most bytes one image is given in: base64 makes it a third larger,
/// and the hosts' APIs take an image of up to 5 MB so.
pub const GIVEN_MOST: usize = 3_750_000;

/// The most bytes the images of one answer are given in together: a third
/// larger in base64, with the answer's text, within the 16 MiB line.
pub const ANSWER_MOST: usize = 10 * 1024 * 1024;

/// The longest side of an image that is read in to be scaled.
const READ_SIDE: u32 = 20_000;

/// The most memory reading in one image may take; scaling it takes no more
/// than the image it makes (`DynamicImage::thumbnail`).
const READ_MEMORY: u64 = 512 * 1024 * 1024;

/// JPEG qualities tried in turn, best first, for an image given as a JPEG.
const QUALITIES: [u8; 6] = [85, 75, 65, 55, 45, 35];

/// The shortest long side an image is scaled down to so that it fits the
/// bytes it may be given in.
const LEAST_SIDE: u32 = 32;

/// An image as it is given.
#[derive(Debug)]
pub struct Fitted {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
}

/// The fewest bytes an image is given in, as far as an answer's room for one
/// more is judged before it is made fit.
pub const LEAST: usize = 16 * 1024;

/// Whether an image this large, in so many bytes, is given as it is where it
/// is made (`fastctx view`), for a host that shows an image of up to `most`
/// bytes.
pub fn fits(width: u32, height: u32, length: usize, most: usize) -> bool {
    width.max(height) <= LONG_SIDE && length <= PREFERRED.min(most)
}

/// Whether an image this large, in so many bytes, is passed on as it is by
/// what assembles an answer for a host that shows an image of up to `most`
/// bytes: one fitted where it was made is not encoded again.
pub fn given(width: u32, height: u32, length: usize, most: usize) -> bool {
    width.max(height) <= LONG_SIDE && length <= GIVEN_MOST.min(most)
}

/// `bytes`, an image of `mime`, made fit for a host that shows an image of
/// up to `most` bytes: scaled down to `LONG_SIDE` where it is larger, and
/// encoded again: as a PNG where it was not a JPEG and the PNG is no more
/// than `PREFERRED`, else as the smaller of the PNG and a JPEG, and as a JPEG
/// of lower quality until it is within `most`, scaled down further where no
/// quality brings it within. An animated image is given as its first frame.
/// Why not, where it cannot be.
pub fn fit(bytes: &[u8], mime: &str, most: usize) -> Result<Fitted, String> {
    let most = most.min(GIVEN_MOST);
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::WebP,
        other => return Err(format!("{other} images are not scaled")),
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(READ_SIDE);
    limits.max_image_height = Some(READ_SIDE);
    limits.max_alloc = Some(READ_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|error| error.to_string())?;
    // Turned upright as a camera's photograph says it is held.
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    image.apply_orientation(orientation);
    // Averaged down by areas: sharp for screenshots of text, and no buffer
    // beyond the image it makes.
    let mut image =
        if image.width().max(image.height()) > LONG_SIDE { image.thumbnail(LONG_SIDE, LONG_SIDE) } else { image };
    loop {
        let (width, height) = (image.width(), image.height());
        let smallest = match encoded(&image, format, most)? {
            Ok(fitted) => return Ok(fitted),
            Err(smallest) => smallest,
        };
        // Smaller by the area its smallest encoding should shrink by, with a
        // tenth to spare, as an image's bytes go about with its pixels.
        let shrink = ((most as f64 / smallest as f64).sqrt() * 0.9).min(0.9);
        let side = (f64::from(width.max(height)) * shrink) as u32;
        if side < LEAST_SIDE {
            return Err(format!("at {width}x{height} no encoding of it comes within {most} bytes"));
        }
        image = image.thumbnail(side, side);
    }
}

/// `image`, first read as `format`, encoded within `most` bytes at its size
/// (as `fit` says), or the fewest bytes any encoding of it took.
fn encoded(image: &DynamicImage, format: ImageFormat, most: usize) -> Result<Result<Fitted, usize>, String> {
    let (width, height) = (image.width(), image.height());
    let mut png = if format == ImageFormat::Jpeg { None } else { Some(png(image)?) };
    if let Some(bytes) = png.take_if(|png| png.len() <= PREFERRED.min(most)) {
        return Ok(Ok(Fitted { bytes, mime: "image/png", width, height }));
    }
    let converted;
    let flat = match image.as_rgb8() {
        Some(rgb) => rgb,
        None => {
            converted = flattened(image);
            &converted
        }
    };
    let mut smallest = png.as_ref().map_or(usize::MAX, Vec::len);
    for quality in QUALITIES {
        let jpeg = jpeg(flat, quality)?;
        // A PNG smaller than the best JPEG is given as it is.
        if let Some(bytes) = png.take().filter(|png| png.len() <= jpeg.len() && png.len() <= most) {
            return Ok(Ok(Fitted { bytes, mime: "image/png", width, height }));
        }
        if jpeg.len() <= most {
            return Ok(Ok(Fitted { bytes: jpeg, mime: "image/jpeg", width, height }));
        }
        smallest = smallest.min(jpeg.len());
    }
    Ok(Err(smallest))
}

/// The image as an 8-bit PNG, with an alpha channel only where it has one.
fn png(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let encoder = PngEncoder::new(&mut out);
    let written = match image {
        DynamicImage::ImageRgb8(rgb) => rgb.write_with_encoder(encoder),
        DynamicImage::ImageRgba8(rgba) => rgba.write_with_encoder(encoder),
        _ if image.color().has_alpha() => image.to_rgba8().write_with_encoder(encoder),
        _ => image.to_rgb8().write_with_encoder(encoder),
    };
    written.map_err(|error| error.to_string())?;
    Ok(out)
}

fn jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality)).map_err(|error| error.to_string())?;
    Ok(out)
}

/// The image without its alpha channel, as if laid on white paper: a JPEG
/// holds no transparency, and what is transparent is most often meant to
/// show the page behind it.
pub(crate) fn flattened(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let converted;
    let rgba = match image.as_rgba8() {
        Some(rgba) => rgba,
        None => {
            converted = image.to_rgba8();
            &converted
        }
    };
    let mut flat = RgbImage::new(rgba.width(), rgba.height());
    for (to, from) in flat.pixels_mut().zip(rgba.pixels()) {
        let alpha = u16::from(from.0[3]);
        for channel in 0..3 {
            let over = u16::from(from.0[channel]) * alpha + 255 * (255 - alpha);
            to.0[channel] = (over / 255) as u8;
        }
    }
    flat
}
