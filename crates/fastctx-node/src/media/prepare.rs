//! Stage exactly one authorized, immutable input for the running Codex
//! turn. Reads use the same cross-machine file and receipt paths as the UI.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_net::file_read::Part;
use fastctx_types::{
    Address, ResidentId,
    access::Acting,
    attachments::{AttachmentSource, ToolImage},
    file_read::{FileRange, ReadFileRequest},
    ipc::{Failure, Peer},
    media::{Prepared, Reference, Source},
};
use image::{ImageDecoder as _, ImageFormat, ImageReader};
use sha2::{Digest as _, Sha256};
use std::io::{BufReader, Seek as _};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt as _;

use crate::{Node, attachments, file_read, logins::workbench};

const LIMIT: u64 = 32 << 20;
static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub(crate) async fn file(
    node: &Arc<Node>,
    peer: &Peer,
    resident: ResidentId,
    requested: Option<String>,
    reference: Reference,
) -> Result<Box<Prepared>, Failure> {
    let (about, _) =
        node.residents.about(&resident).ok_or_else(|| Failure::refused("this conversation is unavailable"))?;
    if !matches!(peer,Peer::Session{host} if host.agent.as_str()=="codex")
        || about.host.agent.as_str() != "codex"
        || !about.world_started
    {
        return Err(Failure::refused("prepare_media requires a Fastctx Codex workbench conversation"));
    }
    let acting = crate::authorization::resident(node, &resident)?;
    workbench::may_start(node, &acting, "codex", about.home.as_deref())?;
    let thread = about.session.as_deref().ok_or_else(|| Failure::not_run("there is no active Codex thread"))?;
    let host = node.codex.of(node, &about)?;
    let turn = host.running_turn(thread).ok_or_else(|| Failure::not_run("there is no active Codex turn"))?;
    if requested.as_ref().is_some_and(|t| t != &turn) {
        return Err(Failure::not_run("the turn that requested the original has ended"));
    }
    let _permit = tokio::time::timeout(Duration::from_secs(15), READERS.acquire())
        .await
        .map_err(|_| Failure::not_run("other media references are still being read"))?
        .map_err(|_| Failure::not_run("the media reader stopped"))?;
    let (mut reader, name, receipt) = open(node, &resident, &acting, reference).await?;
    let mut spool = tokio::fs::File::from_std(fastctx_platform::task::blocking(tempfile::tempfile).await.map_err(io)?);
    let mut digest = Sha256::new();
    let mut size = 0;
    let mut expected = None;
    loop {
        match reader.recv().await.ok_or_else(|| Failure::new("the media transfer ended early"))?? {
            Part::Opened(info) if expected.is_none() && info.offset == 0 && info.length == info.file.size => {
                if info.length == 0 {
                    return Err(Failure::not_run("the selected file is empty"));
                }
                if info.length > LIMIT {
                    return Err(Failure::not_run("select an image or signed Sound .dat of at most 32 MiB"));
                }
                expected = Some(info.length);
            }
            Part::Chunk { offset, bytes }
                if offset == size && expected.is_some_and(|n| size + bytes.len() as u64 <= n) =>
            {
                size += bytes.len() as u64;
                digest.update(&bytes);
                spool.write_all(&bytes).await.map_err(io)?;
            }
            Part::Finished(Err(failure)) => return Err(Failure::new(failure.message)),
            Part::Finished(Ok(done)) if Some(size) == expected && done.bytes == size && done.file.size == size => break,
            _ => return Err(Failure::new("the selected file changed or arrived incomplete")),
        }
    }
    let sha256 = format!("{:x}", digest.finalize());
    if let Some((length, hash)) = receipt
        && (size != length || !sha256.eq_ignore_ascii_case(&hash))
    {
        return Err(Failure::not_run(
            "the original is unavailable or changed; attach it again rather than using a preview",
        ));
    }
    spool.flush().await.map_err(io)?;
    let mut file = spool.into_std().await;
    let (file, ext, preview) = fastctx_platform::task::spawn_blocking(move || {
        let (ext, preview) = inspect(&mut file, &name)?;
        Ok::<_, Failure>((file, ext, preview))
    })
    .await
    .map_err(io)??;
    node.residents.active(&resident)?;
    if crate::authorization::resident(node, &resident)? != acting {
        return Err(Failure::refused("the conversation account changed"));
    }
    workbench::may_start(node, &acting, "codex", about.home.as_deref())?;
    let path = host.prepare_media(thread, &turn, file, ext).await.map_err(Failure::new)?;
    Ok(Box::new(Prepared { path, size, sha256, preview }))
}

fn io(e: impl std::fmt::Display) -> Failure {
    Failure::new(format!("reading the media reference: {e}"))
}

async fn open(
    node: &Arc<Node>,
    resident: &ResidentId,
    acting: &Acting,
    reference: Reference,
) -> Result<(tokio::sync::mpsc::Receiver<Result<Part, Failure>>, String, Option<(u64, String)>), Failure> {
    let (attachment, name) = match reference {
        Reference::Source { source: Source::File { machine, path } } => {
            if node.is_here(&machine) {
                node.judged_afresh(acting, || node.authorize_here(acting)).await?;
            }
            let request = ReadFileRequest { path: path.clone(), range: FileRange::All };
            return Ok((file_read::start(node.clone(), acting.clone(), Some(machine), request), path, None));
        }
        Reference::Source { source: Source::Attachment { id } } => {
            let file = attachments::requested::given(node, resident, &id).await?;
            let name = file.file.name.clone();
            (AttachmentSource::Upload(file), name)
        }
        Reference::Picture { turn, item } => {
            if turn.is_empty() || item.is_empty() || turn.len() > 256 || item.len() > 256 {
                return Err(Failure::not_run("specify the generated image's turn and item"));
            }
            let owner = Address { resident: resident.clone(), machine: node.machine() };
            (
                AttachmentSource::ToolImage {
                    owner,
                    tool_image: ToolImage { turn: Some(turn), item, image: 0, record: None },
                },
                String::new(),
            )
        }
    };
    let receipt = match &attachment {
        AttachmentSource::Upload(file) => Some((file.file.size, file.file.sha256.clone())),
        _ => None,
    };
    Ok((file_read::attachment_for(node.clone(), Some(acting.clone()), attachment, FileRange::All), name, receipt))
}

/// The displayed preview is deliberately not the image sent for editing.
/// Sound alone verifies a state file's signature and continuation rules.
fn inspect(file: &mut std::fs::File, name: &str) -> Result<(&'static str, Option<String>), Failure> {
    file.rewind().map_err(io)?;
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format().map_err(io)?;
    let extension = match reader.format() {
        Some(ImageFormat::Png) => "png",
        Some(ImageFormat::Jpeg) => "jpg",
        Some(ImageFormat::WebP) => "webp",
        Some(ImageFormat::Gif) => "gif",
        None if name.to_ascii_lowercase().ends_with(".dat") => return Ok(("dat", None)),
        _ => {
            return Err(Failure::not_run(
                "use PNG, JPEG, WebP or GIF for image editing, or the matching signed .dat from Sound for audio extension, not a WAV or MP3",
            ));
        }
    };
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(128 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(io)?;
    let orientation = decoder.orientation().map_err(io)?;
    if u64::from(decoder.dimensions().0) * u64::from(decoder.dimensions().1) > 24_000_000 {
        return Err(Failure::not_run("the picture is too large for a reference preview (24 megapixels)"));
    }
    let mut photo = image::DynamicImage::from_decoder(decoder).map_err(io)?;
    photo.apply_orientation(orientation);
    let small = if photo.width() > 960 || photo.height() > 960 { photo.thumbnail(960, 960) } else { photo };
    let mut preview = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut preview, 85).encode_image(&small.to_rgb8()).map_err(io)?;
    Ok((extension, Some(STANDARD.encode(preview))))
}
