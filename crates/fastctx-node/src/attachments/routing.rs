//! Send file data from the uploader to the selected computer. Only a
//! reservation and its receipt pass through the conversation machine.

use super::*;
use crate::admission::Asker;
use fastctx_net::{link::Link, storage};
use fastctx_types::access::HubAccount;
use fastctx_types::storage::{Original, Upload};

pub(super) struct Route {
    link: Arc<Link>,
    account: HubAccount,
    home: Written,
    destination: MachineName,
}

/// Existing clients may send an ordinary upload, a composer operation,
/// or a Sent envelope. The choice is made before reading their byte stream.
pub(super) async fn choose(
    node: &Arc<Node>,
    target: &UploadTarget,
    machine: Option<&Written>,
) -> Result<Option<Route>, Failure> {
    if !node.links().iter().any(|link| link.view().storage) {
        return Ok(None);
    }
    let (home, account, preferred) = match target {
        UploadTarget::Sent { machine, account, files_on, .. } => {
            (machine.clone(), account.clone(), files_on.as_ref().map(|at| &at.name))
        }
        UploadTarget::Resident { resident } if machine.is_none() && node.residents.about(resident).is_none() => {
            (crate::colleagues::find_for(node, &Acting::Here, resident).await?, None, None)
        }
        _ => (machine.cloned().unwrap_or_else(|| node.machine().into()), None, None),
    };
    let acting = destinations::sender(node, &home, target, account.as_ref())?;
    let Some(account) = crate::placement::account(node, &acting, account)? else { return Ok(None) };
    let link = node.link_of(&account.hub).ok_or_else(|| failure("the upload account is not connected"))?;
    if home.hub.as_ref().is_some_and(|hub| *hub != link.hub_name()) || !link.view().storage {
        return Ok(None);
    }
    let Some(destination) =
        storage::route(&link, &account.account, &home.name, preferred).await.map_err(Failure::not_run)?
    else {
        return Ok(None);
    };
    Ok(Some(Route { link, account, home, destination: destination.computer }))
}

pub(super) async fn upload(
    node: &Arc<Node>,
    route: Route,
    target: UploadTarget,
    file: UploadFile,
    composer: Option<fastctx_types::composer::UploadScope>,
    source: FrameReader,
) -> Result<Uploaded, Failure> {
    let Route { link, account, home, destination } = route;
    let (target, operation) = match target {
        UploadTarget::Sent { target, operation, .. } => (*target, operation),
        target => (
            target,
            composer
                .as_ref()
                .map(|scope| scope.operation.clone())
                .unwrap_or_else(|| crate::speech::new_id("upload").to_string()),
        ),
    };
    let acting = Acting::one(account.hub.clone(), account.account.clone());
    if node.is_me(&destination) {
        let original = originals::identity(node, &account, &node.machine(), &operation)?;
        return sent::upload(node, &acting, home, target, operation, file, composer, source, Some(Box::new(original)))
            .await;
    }
    let size = file.size;
    let upload = Upload { home: home.name.clone(), target, operation, file: file.clone(), composer };
    let feed: Feed = Box::new(move |stream| Box::pin(forward(source, stream, size, true)));
    let reply = link
        .call_with_stream(
            &destination,
            &account.account,
            Purpose::Hands,
            RemoteCall::StoreUpload { upload: Box::new(upload) },
            feed,
        )
        .await
        .map_err(storage::upload_failure)??;
    let uploaded = match reply {
        RemoteReply::Uploaded(attachment) => Uploaded { attachment, composer: None },
        RemoteReply::ComposerUploaded(result) => {
            Uploaded { attachment: result.attachment, composer: Some(result.updated) }
        }
        _ => return Err(failure("the storage computer did not return an upload receipt")),
    };
    let receipt = &uploaded.attachment;
    let view = link.view();
    if !view.same(&receipt.owner.machine, &destination)
        || !view.same(&receipt.conversation().machine, &home.name)
        || receipt.original.as_ref().is_none_or(|key| key.account != account)
        || receipt.file != file
    {
        return Err(failure("the upload receipt differs from the requested file or destination"));
    }
    Ok(uploaded)
}

pub(crate) async fn receive(
    node: &Arc<Node>,
    sender: &Asker,
    upload: Upload,
    stream: Stream,
) -> Result<Uploaded, Failure> {
    let account = HubAccount { hub: sender.hub.clone(), account: sender.account.clone() };
    let key = originals::identity(node, &account, &sender.machine, &upload.operation)?;
    let link = originals::link(node, &key)?;
    let home = Written { name: upload.home, hub: Some(link.hub_name()) };
    let actor = Acting::one(sender.hub.clone(), sender.account.clone());
    if node.is_here(&home) {
        if let UploadTarget::Resident { resident } = &upload.target
            && !crate::record_ownership::resident(node, resident, &sender.hub, &sender.account)
        {
            return Err(Failure::refused("this account cannot attach a file to the conversation"));
        }
        check_project(node, &actor, &upload.target, &upload.file).await?;
    }
    Box::pin(sent::receive(
        node,
        &sender.machine,
        &actor,
        home,
        upload.target,
        upload.operation,
        upload.file,
        upload.composer,
        true,
        stream,
        Some(Box::new(key)),
    ))
    .await
}

/// Only the account's own storage computer can reserve for a separate
/// uploader. Its authenticated network and account must match the key.
pub(crate) fn storage(node: &Node, storage: &Asker, key: &Original) -> Result<(), Failure> {
    if key.account.hub != storage.hub || key.account.account != storage.account {
        return Err(Failure::refused("the attachment's account differs from its sender"));
    }
    let link = originals::link(node, key)?;
    if !link.view().member(&storage.machine).is_some_and(|m| m.is_machine() && storage::owned(m, &storage.account)) {
        return Err(Failure::refused("this account does not own the file's storage computer"));
    }
    Ok(())
}
