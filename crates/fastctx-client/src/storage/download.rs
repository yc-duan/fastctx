//! Stream original bytes to a new file. The destination is published
//! only after the full read, size and digest have all been verified.

use super::{Error, World};
use crate::file_read::Read;
use fastctx_platform::{Staged, task::blocking};
use fastctx_types::attachments::Attachment;
use sha2::{Digest, Sha256};
use std::path::Path;

pub async fn save_as(world: &World, attachment: Attachment, to: &Path) -> Result<(), Error> {
    let target = to.to_owned();
    let expected = attachment.file.clone();
    let mut reading = world.read_attachment(attachment);
    let mut bytes = 0u64;
    let mut hash = Sha256::new();
    let mut pending = None;
    while let Some(piece) = reading.next().await? {
        match piece {
            Read::Opened(_) => {
                bytes = 0;
                hash = Sha256::new();
                let file = target.clone();
                pending = Some(blocking(move || Staged::create(&file, None)).await?);
            }
            Read::Bytes(part) => {
                let Some(mut staging) = pending.take() else {
                    return Err(Error::Unexpected("file data before opening".into()));
                };
                bytes += part.len() as u64;
                hash.update(&part);
                pending = Some(
                    blocking(move || {
                        staging.write_all(&part)?;
                        Ok::<_, std::io::Error>(staging)
                    })
                    .await?,
                );
            }
        }
    }
    let Some(pending) = pending else { return Err(Error::Unexpected("the file was not opened".into())) };
    if bytes != expected.size || format!("{:x}", hash.finalize()) != expected.sha256 {
        return Err(Error::Other("the file does not match the original".into()));
    }
    blocking(move || pending.commit_new()).await?;
    Ok(())
}
