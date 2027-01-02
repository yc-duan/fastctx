//! The user's original-byte reads, with bounded backpressure all the way
//! from the interface through the data connection to the opened file.

mod ipc;
mod local;
mod remote;

use fastctx_types::access::Written;
use std::sync::Arc;

use fastctx_types::access::{Acting, Purpose};
use fastctx_types::file_read::*;
use fastctx_types::ipc::Failure;
use tokio::sync::mpsc;

use crate::Node;

use fastctx_net::file_read::Part;

type Sender = mpsc::Sender<Result<Part, Failure>>;
type Receiver = mpsc::Receiver<Result<Part, Failure>>;

pub(crate) fn start(node: Arc<Node>, acting: Acting, machine: Option<Written>, request: ReadFileRequest) -> Receiver {
    // At most one data-message payload waits between the file/network and
    // IPC. Slow interfaces therefore stop the producer instead of buffering.
    let (sender, receiver) = mpsc::channel(1);
    fastctx_platform::task::spawn(async move {
        tokio::select! {
            () = sender.closed() => {},
            result = async {
                match machine.filter(|machine| !node.is_here(machine)) {
                    None => {
                        let path = request.path.clone();
                        crate::replicas::sync::repair_paths(&node, &[std::path::PathBuf::from(&path)])
                            .await.map_err(Failure::new)?;
                        Ok(local::read(node.machine(), request, &sender).await.map_err(|mut error| {
                            error.message = format!("{}:{path}: {}", node.machine(), error.message);
                            error
                        }))
                    }
                    Some(machine) => match node.speaking(&acting, &machine, Purpose::Hands).await {
                        Ok((link, account)) => {
                            fastctx_net::file_read::read(&link, machine.name, account, request, &sender).await
                        }
                        Err(failure) => Err(Failure::new(failure.to_string())),
                    },
                }
            } => { let _ = sender.send(result.map(Part::Finished)).await; }
        }
    });
    receiver
}

use crate::attachment_files::Cancel;

fn start_attachment(
    node: Arc<Node>,
    attachment: fastctx_types::attachments::AttachmentSource,
    range: FileRange,
) -> Receiver {
    attachment_for(node, None, attachment, range)
}

/// Reads the attachment `attachment` names from wherever it is kept: for
/// `acting`, or, without one, for whom this machine acts as itself.
pub(crate) fn attachment_for(
    node: Arc<Node>,
    acting: Option<Acting>,
    attachment: fastctx_types::attachments::AttachmentSource,
    range: FileRange,
) -> mpsc::Receiver<Result<Part, Failure>> {
    let (sender, receiver) = mpsc::channel(1);
    fastctx_platform::task::spawn(async move {
        let cancel = Cancel(Arc::new(std::sync::atomic::AtomicBool::new(false)));
        tokio::select! {
            () = sender.closed() => {},
            result = async {
                let viewer = acting.is_none();
                let (mut attachment, mut acting) = match &attachment {
                    fastctx_types::attachments::AttachmentSource::Upload(receipt) =>
                        match { let (finding, receipt) = (node.clone(), receipt.clone()); fastctx_platform::task::blocking(move || crate::attachments::forwarded::original(&finding, &receipt)).await }? {
                            Some((original, acting)) => (original.into(), acting),
                            None => (attachment, acting.clone().unwrap_or(Acting::Here)),
                        },
                    _ => (attachment, acting.clone().unwrap_or(Acting::Here)),
                };
                crate::attachments::compatibility::recover(&node,&acting,&mut attachment).await?;
                let mut via = None;
                if let fastctx_types::attachments::AttachmentSource::Upload(receipt) = &mut attachment
                    && let Some(key) = receipt.original.as_deref() {
                    let account = key.account.clone();
                    if !node.serves(&acting, &account.hub, &account.account) {
                        return Err(Failure::refused("the file belongs to another account"));
                    }
                    let link = crate::attachments::originals::link(&node,key)?;
                    fastctx_net::storage::files::locate(&link,receipt).await?;
                    acting = Acting::one(account.hub, account.account);
                    via = Some(link.hub_name());
                }
                let machine=if via.is_none(){
                    let target=crate::relocation::attachments::holder(&node,&acting,attachment.owner()).await?;
                    via=target.hub;
                    target.name
                }else{attachment.owner().machine.clone()};
                // Kept elsewhere, its original in the asset library here:
                // read from it, that machine offline or not (§28.27).
                if !node.is_here(&machine.clone().into())
                    && let fastctx_types::attachments::AttachmentSource::Upload(receipt) = &attachment
                    && let Some(read) = from_library(&node, receipt, range.clone(), &sender).await
                {
                    return Ok(read);
                }
                if viewer && !node.is_me(&machine)
                    && let Some(file) = crate::attachment_files::replica(&node, &attachment, cancel.0.clone()).await
                {
                    let request = ReadFileRequest { path: crate::world::native(&file.path), range };
                    return Ok(local::read_attachment(node.machine(), request, Some(file.description.clone()),
                        Some(file.snapshot.clone()), file.version.clone(), &sender).await);
                }
                if !node.is_here(&machine.clone().into()) {
                    let destination = fastctx_types::access::Written { name: machine.clone(),hub:via };
                    node.settled(&destination).await;
                    let speakers = node.speakers(&acting, &destination, fastctx_types::remote::RemoteCall::ReadAttachment {
                        attachment: attachment.clone(), range: range.clone(), read: 0,
                    }.purpose()).map_err(|error| Failure::new(error.to_string()))?;
                    let mut refused = None;
                    for (link,account) in speakers {
                        if link.view().member(&machine).is_some_and(|member| !member.online) {
                            refused = Some(Failure::not_run(format!("the original is on {machine}; {machine} is currently offline")));
                            continue;
                        }
                        match fastctx_net::file_read::read_attachment(&link,machine.clone(),account,attachment.clone(),range.clone(),&sender).await {
                            Err(error) if error.not_run => refused = Some(error),
                            result => return result,
                        }
                    }
                    return Err(refused.expect("speakers names at least one account"));
                }
                // Its own copy here gone, an upload's original is read from
                // the asset library here all the same (PP20).
                let upload = match &attachment {
                    fastctx_types::attachments::AttachmentSource::Upload(receipt) => Some(receipt.clone()),
                    _ => None,
                };
                let file = match crate::attachment_files::resolve(&node, attachment, cancel.0.clone()).await {
                    Ok(file) => file,
                    Err(failure) => match &upload {
                        Some(receipt) => match from_library(&node, receipt, range.clone(), &sender).await {
                            Some(read) => return Ok(read),
                            None => return Err(failure),
                        },
                        None => return Err(failure),
                    },
                };
                let request = ReadFileRequest { path: { let path = file.path.clone(); fastctx_platform::task::blocking(move || crate::world::native(&path)).await }, range };
                Ok(local::read_attachment(node.machine(), request, Some(file.description.clone()), Some(file.snapshot.clone()), file.version.clone(), &sender).await)
            } => { let _ = sender.send(result.map(Part::Finished)).await; }
        }
    });
    receiver
}

/// An upload's original read from the asset library here, if it holds it
/// for one logged in here: told as the original it is (PP18), under a
/// version its bytes make, so a reading broken off goes on (PP19).
async fn from_library(
    node: &Arc<Node>,
    receipt: &fastctx_types::attachments::Attachment,
    range: FileRange,
    sender: &Sender,
) -> Option<FileReadResult> {
    let passing = crate::attachments::kept_here::original(node, receipt).await?;
    let description = fastctx_types::attachments::AttachmentFile {
        name: receipt.file.name.clone(),
        media_type: receipt.file.media_type.clone(),
        source: fastctx_types::attachments::AttachmentFileSource::Original,
    };
    let request = ReadFileRequest { path: crate::world::native(passing.path()), range };
    let version = Some(format!("sha256:{}", receipt.file.sha256));
    let read = local::read_attachment(node.machine(), request, Some(description), None, version, sender).await;
    drop(passing);
    Some(read)
}

pub(super) use ipc::serve as serve_local;
pub(super) use ipc::serve_attachment as serve_attachment_local;
pub(super) use remote::serve;
pub(super) use remote::serve_attachment;
