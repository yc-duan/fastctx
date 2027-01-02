//! Stored originals are pulled by their destination. A move becomes visible
//! only when the complete file is verified and the directory accepts the
//! change. Every earlier receipt continues to refer to the same file ID.

use super::*;
use fastctx_net::file_read::Part;
use fastctx_net::{
    link::Link,
    storage::{self, files},
};
use fastctx_types::{
    AccountName,
    file_read::FileRange,
    storage::{Answer, Change, Entry, File, Transfer},
};

pub(crate) async fn run(
    node: &Arc<Node>,
    link: &Arc<Link>,
    from: &MachineName,
    account: &AccountName,
    opened: i64,
    transfer: Transfer,
) -> Result<Answer, Failure> {
    let view = link.view();
    let key = files::key(link, account, transfer.id).map_err(Failure::refused)?;
    if !view.logged_in(from, account)
        || key.opened != opened
        || storage::computer(&view, account, &transfer.computer).is_none_or(|member| !view.is_me(&member.name))
    {
        return Err(Failure::refused("only the signed-in owner can manage a file on this computer"));
    }
    let (version, file) = files::get(link, &key).await.map_err(failure)?;
    let file = file.ok_or_else(Failure::original_gone)?;
    let here = file.computer == transfer.computer;
    if matches!(transfer.change, Change::Move) && here {
        return Ok(Answer::Changed { entry: Some(Box::new(Entry { file, version: version.expect("present file") })) });
    }
    // Reattaching an immutable original only adds a use. Another draft,
    // or a retry of this one after losing its answer, can already have
    // advanced the directory without changing the file or its holder.
    if matches!(transfer.change, Change::Move) && version != Some(transfer.expected) {
        return Err(failure("this file changed elsewhere; refresh and try again"));
    }
    let acting = Acting::one(key.account.hub.clone(), account.clone());
    match transfer.change {
        Change::Attach { home, target, operation, composer } => {
            let mut machine = Written { name: home, hub: Some(link.hub_name()) };
            if let UploadTarget::Resident { resident } = target.conversation_target() {
                machine = crate::relocation::destination(node, &acting, resident, &machine).await?;
            }
            let view = crate::authorization::current_view(link)?;
            if !here || view.admits(from, account, &machine.name, Purpose::Agents).is_err() {
                return Err(Failure::refused("choose a file and conversation available to this account"));
            }
            let uploaded = sent::reuse(node, from, &acting, &machine, *target, file, operation, composer).await?;
            Ok(Answer::Attached {
                attachment: Box::new(uploaded.attachment),
                composer: uploaded.composer.transpose()?.map(Box::new),
            })
        }
        Change::Move => {
            take(node, link, &acting, &file, &transfer.computer, None).await?;
            let (version, file) = files::get(link, &key).await.map_err(failure)?;
            let entry = version.zip(file).map(|(version, file)| Box::new(Entry { version, file }));
            Ok(Answer::Changed { entry })
        }
    }
}

/// A login packet is an alternate source of the same immutable bytes.
/// The storage computer and the account ledger still decide the move.
#[cfg(target_os = "linux")]
pub(crate) async fn carried(node: &Arc<Node>, link: &Arc<Link>, file: File, source: PathBuf) -> Result<(), Failure> {
    let view = link.view();
    let me = view
        .me()
        .filter(|m| storage::owned(m, &file.original.account.account))
        .ok_or_else(|| Failure::refused("not this file's owner"))?;
    take(node, link, &Acting::Here, &file, &storage::id(me), Some(source)).await
}

async fn take(
    node: &Arc<Node>,
    link: &Arc<Link>,
    acting: &Acting,
    file: &File,
    computer: &str,
    payload: Option<PathBuf>,
) -> Result<(), Failure> {
    let key = &file.original;
    let lock = receive(node, acting, file, payload).await?;
    files::update(link, key, |prior| {
        let mut latest = prior.ok_or("the original has been deleted")?;
        if latest.file != file.file || latest.computer != file.computer {
            return Err("the original moved elsewhere during transfer".into());
        }
        latest.computer = computer.to_owned();
        latest.name = node.machine();
        Ok(Some(latest))
    })
    .await
    .map_err(failure)?;
    registration::confirmed(node, key).await;
    drop(lock);
    Ok(())
}

/// Resume the transfer at the last byte written. The incremental digest
/// covers both the previous prefix and the arriving suffix.
async fn receive(
    node: &Arc<Node>,
    acting: &Acting,
    file: &File,
    payload: Option<PathBuf>,
) -> Result<FileLock, Failure> {
    let (working, mut destination) = (node.clone(), file.download());
    let (lock, arriving) = fastctx_platform::task::blocking(move || {
        let key = destination.original.as_deref().expect("stored file");
        let folder = originals::directory(&working, key);
        fastctx_platform::ensure_private_dir(&folder).map_err(failure)?;
        let lock = FileLock::try_acquire(&folder.join("upload.lock"))
            .map_err(failure)?
            .ok_or_else(|| Failure::unanswered("this file is being transferred"))?;
        let receipt = folder.join("receipt.json");
        if fastctx_platform::disk::is_there(receipt) {
            let kept = originals::local(&working, key, &destination.file)?;
            verified_original(&working, &kept, &Default::default())?;
            return Ok::<_, Failure>((lock, None));
        }
        destination.owner.machine = working.machine();
        let mut arriving = arriving_in(&folder, destination, true)?;
        arriving.keep = true;
        Ok((lock, Some(arriving)))
    })
    .await?;
    let Some(mut incoming) = arriving else { return Ok(lock) };
    if let Some(payload) = payload {
        fastctx_platform::task::blocking(move || {
            use std::io::Seek as _;
            let mut input = fastctx_platform::disk::open_regular(&payload).map_err(failure)?;
            input.seek(std::io::SeekFrom::Start(incoming.received)).map_err(failure)?;
            let mut buffer = vec![0; UPLOAD_CHUNK];
            loop {
                let size = input.read(&mut buffer).map_err(failure)?;
                if size == 0 {
                    break;
                }
                incoming.write(&buffer[..size])?;
            }
            incoming.finish()
        })
        .await?;
        return Ok(lock);
    }
    if incoming.received < file.file.size {
        let range = FileRange::Range { offset: incoming.received, bytes: file.file.size - incoming.received };
        let mut parts =
            crate::file_read::attachment_for(node.clone(), Some(acting.clone()), file.download().into(), range);
        loop {
            match parts.recv().await.ok_or_else(|| failure("the file transfer ended early"))?? {
                Part::Opened(info) if info.offset == incoming.received && info.file.size == file.file.size => {}
                Part::Chunk { offset, bytes } if offset == incoming.received => {
                    incoming = fastctx_platform::task::blocking(move || {
                        incoming.write(&bytes)?;
                        Ok::<_, Failure>(incoming)
                    })
                    .await?;
                }
                Part::Finished(result) => {
                    result.map_err(failure)?;
                    break;
                }
                _ => return Err(failure("the file changed or its bytes arrived out of order")),
            }
        }
    }
    fastctx_platform::task::blocking(move || incoming.finish()).await?;
    Ok(lock)
}
