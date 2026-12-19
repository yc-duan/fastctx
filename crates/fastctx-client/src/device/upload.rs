//! Uploads retain the caller's reader and use one queued data block. The
//! signed destination receipt is authoritative; an uncertain write is never
//! repeated through a relay or another machine. A shared input's upload that
//! broke is made again by its caller under the same operation, and goes on
//! from what its destination holds: the reader gives the file whole, and
//! what is held is skipped.

use fastctx_platform::sync::Mutex;
use fastctx_types::access::Written;
use std::sync::Arc;

use fastctx_net::link::Feed;
use fastctx_types::MachineName;
use fastctx_types::attachments::{UPLOAD_CHUNK, UploadFile, UploadStart, UploadTarget, Uploaded};
use fastctx_types::ipc::Failure;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::sync::mpsc;

use super::{Device, failed};
use crate::Error;

impl Device {
    pub(crate) async fn upload_scoped(
        &self,
        mut target: UploadTarget,
        machine: Option<Written>,
        file: UploadFile,
        composer: Option<fastctx_types::composer::UploadScope>,
        mut source: impl AsyncRead + Unpin,
    ) -> Result<Uploaded, Error> {
        let machine = match &target {
            UploadTarget::Sent { machine, .. } => machine.clone(),
            UploadTarget::Resident { resident } => self.find(resident, machine).await?,
            _ => machine.ok_or_else(|| failed("choose a machine for the attachment; a device has no local node"))?,
        };
        let session = self.reaching(&machine)?;
        let machine = machine.name;
        if let UploadTarget::Sent { machine: destination, .. } = &mut target {
            *destination = machine.clone().into();
        }
        let account = if let UploadTarget::Sent { account: Some(selected), .. } = &target {
            if selected.hub != session.link.membership().id
                || !session.link.view().logged_in(&session.link.view().me, &selected.account)
            {
                return Err(failed("this device is not logged in to the upload account"));
            }
            selected.account.clone()
        } else {
            session.upload_account(&machine, target.conversation_target())?
        };
        let preferred = match &target {
            UploadTarget::Sent { files_on, .. } => files_on.as_ref().map(|at| &at.name),
            _ => None,
        };
        let storage =
            fastctx_net::storage::route(&session.link, &account, &machine, preferred).await.map_err(failed)?;
        if storage.is_none() && (!file.media_type.starts_with("image/") || preferred.is_some()) {
            match session.link.call(&machine, &account, fastctx_types::access::Purpose::Look, RemoteCall::Facts).await {
                Ok(Ok(RemoteReply::Facts(facts))) if facts.attachment_places => {}
                Ok(Ok(_)) => {
                    return Err(failed(
                        "upgrade the conversation machine to keep files on this account's selected machine",
                    ));
                }
                Ok(Err(error)) => return Err(failed(error)),
                Err(error) => return Err(failed(error)),
            }
        }
        let resumes = storage.is_some()
            || (composer.is_some() || matches!(target, UploadTarget::Sent { .. }))
                && resumes_there(&session, &machine).await?;
        let size = file.size;
        let (sender, mut receiver) = mpsc::channel::<Option<Vec<u8>>>(1);
        let stream_error = Arc::new(Mutex::new(None));
        let feeding_error = stream_error.clone();
        let feed: Feed = Box::new(move |mut stream| {
            Box::pin(async move {
                let sending = async {
                    let mut held = if resumes { stream.hear::<UploadStart>().await?.from } else { 0 };
                    while let Some(bytes) = receiver.recv().await {
                        match bytes {
                            Some(bytes) => {
                                let skipped = held.min(bytes.len() as u64);
                                held -= skipped;
                                if (skipped as usize) < bytes.len() {
                                    stream.send(&bytes[skipped as usize..]).await?;
                                }
                            }
                            None => {
                                stream.say(&"uploaded").await?;
                                return stream.finish().await;
                            }
                        }
                    }
                    Err("the uploader stopped before ending the file".to_string())
                }
                .await;
                if let Err(error) = sending {
                    *feeding_error.lock() = Some(error);
                }
                // The destination can reject the digest or run out of disk while
                // the stream closes. Preserve that signed explanation.
                Ok(())
            })
        });
        let destination = storage.as_ref().unwrap_or(&machine);
        let remote = if storage.is_some() {
            let operation = match &target {
                UploadTarget::Sent { operation, .. } => operation.clone(),
                _ => match &composer {
                    Some(scope) => scope.operation.clone(),
                    None => {
                        format!("upload-{:032x}", u128::from_le_bytes(fastctx_net::sign::random().map_err(failed)?))
                    }
                },
            };
            let upload = fastctx_types::storage::Upload {
                home: machine.clone(),
                target: target.conversation_target().clone(),
                operation,
                file: file.clone(),
                composer,
            };
            RemoteCall::StoreUpload { upload: Box::new(upload) }
        } else {
            RemoteCall::Upload { target: target.clone(), file: file.clone(), composer, resumes }
        };
        let answer = session.link.call_with_stream(destination, &account, remote.purpose(), remote, feed);
        let sending = async {
            let mut buffer = vec![0u8; UPLOAD_CHUNK];
            let mut sent = 0u64;
            loop {
                let read = source
                    .read(&mut buffer)
                    .await
                    .map_err(|error| failed(format!("reading upload source: {error}")))?;
                if read == 0 {
                    if sent != size {
                        return Err(failed(format!("upload source ended at {sent} bytes, expected {size}")));
                    }
                    return Ok(sender.send(None).await.is_ok());
                }
                if read as u64 > size - sent {
                    return Err(failed(format!("upload source exceeds its declared {size} bytes")));
                }
                sent += read as u64;
                if sender.send(Some(buffer[..read].to_vec())).await.is_err() {
                    return Ok(false);
                }
            }
        };
        tokio::pin!(answer, sending);
        let answered = tokio::select! {
            answer = &mut answer => answer,
            sent = &mut sending => {
                sent?;
                answer.await
            }
        };
        let reply = match answered {
            Ok(Ok(reply)) => reply,
            error => {
                // A refusal keeps what it says of itself; a call that got
                // no answer is made again.
                let failure = match error {
                    Ok(Err(error)) => error,
                    Err(error) => Failure::unanswered(error.to_string()),
                    Ok(Ok(_)) => unreachable!(),
                };
                let failure = match stream_error.lock().take() {
                    Some(error) => {
                        Failure { message: format!("{}; source stream: {error}", failure.message), ..failure }
                    }
                    None => failure,
                };
                return Err(crate::CallError::Failed(failure).into());
            }
        };
        let uploaded = match reply {
            RemoteReply::Uploaded(attachment) => Uploaded { attachment, composer: None },
            RemoteReply::ComposerUploaded(result) => {
                Uploaded { attachment: result.attachment, composer: Some(result.updated) }
            }
            _ => return Err(failed(format!("{machine} answered something other than an upload"))),
        };
        let attachment = &uploaded.attachment;
        let owner_matches = match target.conversation_target() {
            UploadTarget::Sent { .. } => false,
            UploadTarget::Resident { resident } => attachment.owner.resident == *resident,
            UploadTarget::Draft { resident, town } => {
                attachment.owner.resident == *resident && attachment.town == *town
            }
            UploadTarget::New { town, .. } => attachment.town == *town,
        };
        // Its machine as the destination names itself now: the name it was
        // asked by may be one it had.
        let view = session.link.view();
        let same_machine = view.same(&attachment.owner.machine, destination)
            && view.same(&attachment.conversation().machine, &machine)
            && storage.as_ref().is_none_or(|_| {
                attachment.original.as_ref().is_some_and(|key| {
                    key.account.hub == session.link.membership().id && key.account.account == account
                })
            });
        if !same_machine || attachment.file != file || !owner_matches {
            return Err(failed("the upload receipt differs from the requested file or destination"));
        }
        Ok(uploaded)
    }
}

/// Whether `machine` keeps what arrived of an upload that broke, and takes
/// it up from there. A machine that cannot be asked cannot take the upload
/// either.
async fn resumes_there(session: &super::Session, machine: &MachineName) -> Result<bool, Error> {
    let Ok(account) = session.account_for(machine, fastctx_types::access::Purpose::Look) else { return Ok(false) };
    match session.link.call(machine, &account, fastctx_types::access::Purpose::Look, RemoteCall::Facts).await {
        Ok(Ok(RemoteReply::Facts(facts))) => Ok(facts.upload_resumes),
        Ok(_) => Ok(false),
        Err(error) => Err(crate::CallError::Failed(Failure::unanswered(error.to_string())).into()),
    }
}

impl super::Session {
    /// Immediately after opening a conversation the presence listing
    /// may still be in flight. Only multiple logins need it to choose
    /// among accounts. The conversation home checks the reservation.
    pub(super) fn upload_account(
        &self,
        machine: &MachineName,
        target: &UploadTarget,
    ) -> Result<fastctx_types::AccountName, Error> {
        if self.link.view().me().is_some_and(|me| me.logins.len() > 1) {
            if let UploadTarget::Resident { resident } = target {
                return self.link.account_of(machine, resident).map_err(failed);
            }
            return Err(failed("choose the account this upload belongs to"));
        }
        self.account_for(machine, fastctx_types::access::Purpose::Agents)
    }
}
