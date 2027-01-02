//! A selected document can be a file or an Android provider pipe. A small
//! selection is read just once. Larger ones retain only a streaming window.
use super::*;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, ReadBuf};

const READ_WITHIN: Duration = Duration::from_secs(120);
type Reader<'a> = &'a mut (dyn AsyncRead + Unpin + Send);

enum Document {
    File(tokio::fs::File),
    #[cfg(target_os = "android")]
    Pipe(tokio::net::unix::pipe::Receiver),
}

impl Document {
    fn reader(&mut self) -> Reader<'_> {
        match self {
            Self::File(file) => file,
            #[cfg(target_os = "android")]
            Self::Pipe(pipe) => pipe,
        }
    }

    async fn rewind(&mut self) -> bool {
        match self {
            Self::File(file) => file.rewind().await.is_ok(),
            #[cfg(target_os = "android")]
            Self::Pipe(_) => false,
        }
    }
}

#[cfg(not(target_os = "android"))]
async fn selected(token: &str) -> Result<Document, NotSaid> {
    let path = std::path::PathBuf::from(token);
    if !path.is_absolute() {
        return Err(failed("a selected document requires an absolute path"));
    }
    fastctx_platform::task::blocking(move || {
        let file = fastctx_platform::file_read::open(&path).map_err(failed)?;
        if !file.metadata().map_err(failed)?.is_file() {
            return Err(failed("the selection is not an ordinary file"));
        }
        Ok(Document::File(tokio::fs::File::from_std(file)))
    })
    .await
}

#[cfg(target_os = "android")]
async fn selected(token: &str) -> Result<Document, NotSaid> {
    use std::os::unix::fs::FileTypeExt;
    let token = token.to_string();
    let (file, pipe) = fastctx_platform::task::blocking(move || {
        let file = crate::android::open_document(&token).map_err(failed)?;
        let pipe = file.metadata().map_err(failed)?.file_type().is_fifo();
        Ok::<_, NotSaid>((file, pipe))
    })
    .await?;
    if pipe {
        // A cancelled blocking read would otherwise outlive the upload
        // until the provider closed the write end.
        return tokio::net::unix::pipe::Receiver::from_file(file).map(Document::Pipe).map_err(failed);
    }
    Ok(Document::File(tokio::fs::File::from_std(file)))
}

async fn open(token: &str) -> Result<Document, NotSaid> {
    tokio::time::timeout(READ_WITHIN, selected(token))
        .await
        .map_err(|_| failed("the document provider did not open this file in time"))?
}

struct Reading<'a> {
    input: Reader<'a>,
    progress: &'a Channel<Read>,
    total: u64,
    hashing: bool,
    waiting: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl<'a> Reading<'a> {
    fn new(input: Reader<'a>, progress: &'a Channel<Read>, hashing: bool) -> Self {
        Self { input, progress, total: 0, hashing, waiting: None }
    }
}

impl AsyncRead for Reading<'_> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut *self.input).poll_read(cx, buf);
        // Count only a pending provider read, not time waiting for network
        // capacity, opening a route, or confirming the remote receipt.
        if result.is_pending() {
            let wait = self.waiting.get_or_insert_with(|| Box::pin(tokio::time::sleep(READ_WITHIN)));
            if wait.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the document provider stopped responding",
                )));
            }
            return Poll::Pending;
        }
        self.waiting = None;
        let length = buf.filled().len() - before;
        if length > 0 {
            let offset = self.total;
            self.total += length as u64;
            let _ = self.progress.send(Read { ticket: 0, offset, length, hashing: self.hashing });
        }
        result
    }
}

async fn digest(mut input: Reading<'_>, size: u64) -> Result<(u64, String, Option<Vec<u8>>), NotSaid> {
    let mut hash = Sha256::new();
    let mut block = vec![0; SLICE];
    let mut single = (size <= SLICE as u64).then(Vec::new);
    loop {
        let n = input.read(&mut block).await.map_err(failed)?;
        if n == 0 {
            break;
        }
        hash.update(&block[..n]);
        if input.total > SLICE as u64 {
            single = None;
        } else if let Some(bytes) = &mut single {
            bytes.extend_from_slice(&block[..n]);
        }
    }
    if size != 0 && input.total != size {
        return Err(failed("the document's size changed while reading"));
    }
    Ok((input.total, format!("{:x}", hash.finalize()), single))
}

pub(super) async fn send(
    world: &World,
    file: &File,
    token: &str,
    progress: &Channel<Read>,
) -> Result<Received, NotSaid> {
    let mut input = open(token).await?;
    let (size, sha256, single) = digest(Reading::new(input.reader(), progress, true), file.size).await?;
    let media_type = if file.media_type.is_empty() {
        fastctx_client::attachments::media_type_of(&file.name).to_owned()
    } else {
        file.media_type.clone()
    };
    let description = UploadFile { name: file.name.clone(), media_type, size, sha256 };
    let mut again = crate::uploading::Retries::default();
    loop {
        let mut memory;
        let input = if let Some(bytes) = single.as_deref() {
            memory = bytes;
            &mut memory as Reader<'_>
        } else {
            if !input.rewind().await {
                input = open(token).await?;
            }
            input.reader()
        };
        match file.send(world, description.clone(), Reading::new(input, progress, false)).await {
            Err(error)
                if error.again
                    && matches!(file.destination, Destination::New { target: UploadTarget::Sent { .. } }) =>
            {
                again.pause(world, file.machine.as_ref(), error.message).await?;
            }
            other => return other,
        }
    }
}
