//! Desktop selections are regular files. An Android provider may hand
//! out a pipe instead. Rewind a
//! regular file and reopen a nonseekable provider for the sending pass.

use super::*;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, ReadBuf};

#[cfg(not(target_os = "android"))]
async fn open(token: &str) -> Result<tokio::fs::File, NotSaid> {
    let path = std::path::PathBuf::from(token);
    if !path.is_absolute() {
        return Err(failed("a selected document requires an absolute path"));
    }
    fastctx_platform::task::blocking(move || {
        let file = fastctx_platform::file_read::open(&path).map_err(failed)?;
        if !file.metadata().map_err(failed)?.is_file() {
            return Err(failed("the selection is not an ordinary file"));
        }
        Ok(tokio::fs::File::from_std(file))
    })
    .await
}

#[cfg(target_os = "android")]
async fn open(token: &str) -> Result<tokio::fs::File, NotSaid> {
    let token = token.to_string();
    fastctx_platform::task::blocking(move || crate::android::open_document(&token))
        .await
        .map(tokio::fs::File::from_std)
        .map_err(failed)
}

struct Reading<'a> {
    input: &'a mut tokio::fs::File,
    progress: &'a Channel<Read>,
    total: u64,
    hashing: bool,
}

impl AsyncRead for Reading<'_> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut *self.input).poll_read(cx, buf);
        let length = buf.filled().len() - before;
        if length > 0 {
            let offset = self.total;
            self.total += length as u64;
            let _ = self.progress.send(Read { ticket: 0, offset, length, hashing: self.hashing });
        }
        result
    }
}

pub(super) async fn send(
    world: &World,
    file: &File,
    token: &str,
    progress: &Channel<Read>,
) -> Result<Received, NotSaid> {
    let mut input = open(token).await?;
    let mut first = Reading { input: &mut input, progress, total: 0, hashing: true };
    let mut hash = Sha256::new();
    let mut block = vec![0; SLICE];
    loop {
        let n = first.read(&mut block).await.map_err(failed)?;
        if n == 0 {
            break;
        }
        hash.update(&block[..n]);
    }
    let size = first.total;
    if file.size != 0 && size != file.size {
        return Err(failed("the document's size changed while reading"));
    }
    let media_type = if file.media_type.is_empty() {
        fastctx_client::attachments::media_type_of(&file.name).to_owned()
    } else {
        file.media_type.clone()
    };
    let description =
        UploadFile { name: file.name.clone(), media_type, size, sha256: format!("{:x}", hash.finalize()) };
    let mut again = fastctx_client::Again::default();
    loop {
        if input.rewind().await.is_err() {
            input = open(token).await?
        }
        let reader = Reading { input: &mut input, progress, total: 0, hashing: false };
        match file.send(world, description.clone(), reader).await {
            Err(error)
                if error.again
                    && matches!(file.destination, Destination::New { target: UploadTarget::Sent { .. } }) =>
            {
                again.broke(error.message);
                again.pause(world, file.machine.as_ref()).await;
            }
            other => return other,
        }
    }
}
