//! Stream a file path through the same verified client as the terminal.

use fastctx_client::attachments::media_type_of;
use fastctx_types::access::Written;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};

use crate::port::ipc::Channel;
use fastctx_client::World;
use fastctx_types::attachments::{Attachment, UploadFile, UploadTarget};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};

/// Only automatic file attempts are bounded. The user can still resume
/// with the same operation; an uncertain receipt is not a new attachment.
#[derive(Default)]
pub(crate) struct Retries {
    failures: u8,
    backoff: fastctx_client::Again,
}

impl Retries {
    pub(crate) async fn pause(
        &mut self,
        world: &World,
        node: Option<&Written>,
        reason: String,
    ) -> Result<(), crate::NotSaid> {
        self.failures += 1;
        if self.failures >= 4 {
            return Err(refused(format!("upload not confirmed after retries: {reason}")));
        }
        self.backoff.broke(reason);
        self.backoff.pause(world, node).await;
        Ok(())
    }
}

/// Uploads the file at `path` on this computer; `sent` hears how many of
/// its bytes have gone so far.
pub async fn from_path(
    world: &World,
    target: UploadTarget,
    node: Option<Written>,
    path: &Path,
    sent: Channel<u64>,
) -> Result<Attachment, String> {
    let name =
        path.file_name().map(|name| name.to_string_lossy().into_owned()).ok_or("an attachment has no file name")?;
    let (size, sha256) = digest(path).await.map_err(|error| format!("{}: {error}", path.display()))?;
    let upload = UploadFile { media_type: media_type_of(&name).to_string(), name, size, sha256 };
    let mut again = Retries::default();
    loop {
        let file = tokio::fs::File::open(path).await.map_err(|error| format!("{}: {error}", path.display()))?;
        match world
            .upload(target.clone(), node.clone(), upload.clone(), Counted { inner: file, sent: sent.clone(), total: 0 })
            .await
        {
            Ok(attachment) => return Ok(attachment),
            Err(error) if matches!(target, UploadTarget::Sent { .. }) && World::unanswered(&error) => {
                again.pause(world, node.as_ref(), error.to_string()).await.map_err(|failure| failure.message)?;
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

async fn digest(path: &Path) -> std::io::Result<(u64, String)> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            return Ok((size, hex(&hasher.finalize())));
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
}

/// Why an upload into the shared input came to nothing: `again` where no
/// answer came, so the page asks again under the same operation and the
/// node answers with what became of it (an attachment already made is not
/// made twice); otherwise the upload failed.
pub(crate) fn not_uploaded(error: fastctx_client::Error) -> crate::NotSaid {
    crate::NotSaid { again: World::unanswered(&error) || World::busy(&error), message: error.to_string() }
}

fn refused(message: String) -> crate::NotSaid {
    crate::NotSaid { message, again: false }
}

pub async fn composer_path(
    world: &World,
    resident: fastctx_types::ResidentId,
    node: Option<Written>,
    scope: fastctx_types::composer::UploadScope,
    path: &Path,
    sent: Channel<u64>,
) -> Result<fastctx_types::composer::UploadResult, crate::NotSaid> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| refused("an attachment has no file name".into()))?;
    let (size, sha256) = digest(path).await.map_err(|error| refused(format!("{}: {error}", path.display())))?;
    let file = tokio::fs::File::open(path).await.map_err(|error| refused(format!("{}: {error}", path.display())))?;
    let upload = UploadFile { media_type: media_type_of(&name).to_string(), name, size, sha256 };
    world
        .upload_composer(resident, node, upload, scope, Counted { inner: file, sent, total: 0 })
        .await
        .map_err(not_uploaded)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A reader that says how many bytes have been read through it.
struct Counted<R> {
    inner: R,
    sent: Channel<u64>,
    total: u64,
}

impl<R: AsyncRead + Unpin> AsyncRead for Counted<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buffer.filled().len();
        let polled = Pin::new(&mut self.inner).poll_read(context, buffer);
        let read = buffer.filled().len() - before;
        if read > 0 {
            self.total += read as u64;
            // The page may have gone; the upload goes on regardless.
            let _ = self.sent.send(self.total);
        }
        polled
    }
}
