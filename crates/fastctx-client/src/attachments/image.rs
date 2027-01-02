//! Only a recognized image gets image-specific treatment. A document
//! provider's display name and MIME hint need not match its byte stream.
use super::{CallError, UploadFile, media_type_of};
use fastctx_types::ipc::Failure;
use std::io::Cursor;
use tokio::io::{AsyncRead, AsyncReadExt};

const SVG: &str = "image/svg+xml";
const FILE: &str = "application/octet-stream";

pub fn header_size(media_type: &str) -> u64 {
    if media_type == SVG { 64 * 1024 } else { 16 }
}

fn svg(header: &[u8]) -> bool {
    use quick_xml::events::Event;
    let mut xml = quick_xml::Reader::from_reader(header);
    loop {
        match xml.read_event() {
            Ok(Event::Start(tag) | Event::Empty(tag)) => return tag.local_name().as_ref() == "svg",
            Ok(Event::Decl(_) | Event::Comment(_) | Event::PI(_) | Event::DocType(_)) => {}
            Ok(Event::Text(text)) if text.as_ref().chars().all(char::is_whitespace) => {}
            _ => return false,
        }
    }
}

/// The receiver enforces image-only routes independently of the sender.
/// Do not trust a filename or open a decoder to identify the header.
pub fn matches(header: &[u8], media_type: &str) -> bool {
    if media_type == SVG {
        svg(header)
    } else {
        image::guess_format(header).is_ok_and(|format| format.to_mime_type() == media_type)
    }
}

fn classify(header: &[u8], hint: &str) -> &'static str {
    if let Ok(format) = image::guess_format(header) {
        return match format {
            image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Gif
            | image::ImageFormat::WebP
            | image::ImageFormat::Bmp
            | image::ImageFormat::Avif => format.to_mime_type(),
            _ => FILE,
        };
    }
    if hint == SVG && svg(header) { SVG } else { FILE }
}

/// Determine the media hint before routing or reserving an operation.
/// The prefix goes back into the same stream. Neither the original name
/// nor the length, digest or any bytes change.
pub(crate) async fn describe<R: AsyncRead + Unpin>(
    mut file: UploadFile,
    mut source: R,
) -> Result<(UploadFile, impl AsyncRead + Unpin), CallError> {
    let mut prefix = Vec::new();
    let mut hint = file.media_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if hint.is_empty() || hint == FILE {
        hint = media_type_of(&file.name).to_owned();
    }
    if hint.starts_with("image/") {
        prefix.resize(file.size.min(header_size(&hint)) as usize, 0);
        source
            .read_exact(&mut prefix)
            .await
            .map_err(|error| CallError::Failed(Failure::new(format!("reading upload source: {error}"))))?;
        file.media_type = classify(&prefix, &hint).into();
    }
    Ok((file, Cursor::new(prefix).chain(source)))
}
