//! A Codex tool call is made at the conversation home. Files are decoded
//! where a job could open them. An attachment is resolved from a delivered
//! receipt at the home and remains at its current storage computer.

pub(crate) mod prepare;

use std::{path::PathBuf, sync::Arc, time::Duration};

use fastctx_types::{
    ResidentId,
    access::{Acting, Purpose, Written},
    ipc::{Failure, Peer},
    media::{Input, Modality, Page, Selection, Source},
    remote::{RemoteCall, RemoteReply},
};

use crate::{Node, attachments, authorization::call_failure, logins::workbench};

pub(crate) fn available(
    node: &Node,
    acting: &Acting,
    resident: Option<&ResidentId>,
    login: Option<&fastctx_types::collab::Caller>,
) -> bool {
    let open =
        |agent: &str, home: Option<&std::path::Path>| agent == "codex" && workbench::is_open(node, acting, agent, home);
    if let Some(id) = resident {
        if let Some((about, _)) = node.residents.about(id) {
            return open(about.host.agent.as_str(), about.home.as_deref());
        }
        return crate::here::born_in(node, id).is_some_and(|(_, agent, home)| open(&agent, home.as_deref()));
    }
    login.is_some_and(|login| open(login.agent.as_str(), login.home.as_deref()))
}

pub(crate) async fn read(
    node: &Arc<Node>,
    peer: &Peer,
    resident: ResidentId,
    source: Source,
    selection: Selection,
) -> Result<Box<Page>, Failure> {
    let Some((about, _)) = node.residents.about(&resident) else {
        return Err(Failure::refused("this conversation is not available"));
    };
    if !matches!(peer, Peer::Session { host } if host.agent.as_str() == "codex") || about.host.agent.as_str() != "codex"
    {
        return Err(Failure::refused("read_media requires a Codex workbench login"));
    }
    let mut acting = crate::authorization::resident(node, &resident)?;
    workbench::may_start(node, &acting, "codex", about.home.as_deref())?;
    let accepts_audio = if about.world_managed()
        && let Some(thread) = about.session.as_deref()
    {
        let host = node.codex.of(node, &about)?;
        tokio::time::timeout(Duration::from_secs(3), host.input_modalities(thread))
            .await
            .ok()
            .flatten()
            .map(|kinds| kinds.iter().any(|kind| kind == "audio"))
    } else {
        None
    };
    if accepts_audio == Some(false)
        && let Some(modes) = &selection.modalities
        && modes.contains(&Modality::Audio)
        && !modes.contains(&Modality::Frames)
    {
        return Err(Failure::not_run("the current Codex model does not accept audio; select one with audio input"));
    }
    // For a mixed request the decoder needs both the original selection
    // and the model capability: only it knows whether there is video.
    let (to, input) = match source {
        Source::File { machine, path } => (machine, Input::File { path }),
        Source::Attachment { id } => {
            let mut receipt = attachments::requested::given(node, &resident, &id).await?;
            let (finding, sent) = (node.clone(), receipt.clone());
            let forwarded =
                fastctx_platform::task::blocking(move || attachments::forwarded::original(&finding, &sent)).await?;
            if let Some((original, _)) = forwarded {
                receipt = original;
            }
            let mut hub = None;
            if let Some(key) = receipt.original.as_deref() {
                if !node.serves(&acting, &key.account.hub, &key.account.account) {
                    return Err(Failure::refused("this file belongs to another account"));
                }
                let link = attachments::originals::link(node, key)?;
                acting = Acting::one(key.account.hub.clone(), key.account.account.clone());
                fastctx_net::storage::files::locate(&link, &mut receipt).await?;
                hub = Some(link.hub_name());
            }
            let machine = if hub.is_some() {
                Written { name: receipt.owner.machine.clone(), hub }
            } else {
                crate::relocation::attachments::holder(node, &acting, &receipt.owner).await?
            };
            (machine, Input::Upload { receipt: Box::new(receipt) })
        }
    };

    node.residents.active(&resident)?;
    let mut page = if node.is_here(&to) {
        // A legacy attachment delivered here may be read by its
        // recipient. It never grants permission to name arbitrary paths.
        if matches!(input, Input::File { .. }) {
            node.judged_afresh(&acting, || node.authorize_here(&acting)).await?;
        }
        decode(node, input, selection, accepts_audio).await?
    } else {
        let (link, account) = node.speaking(&acting, &to, Purpose::Hands).await.map_err(call_failure)?;
        let facts = crate::facts::declared(node, &link, &to.name, &account).await.map_err(call_failure)??;
        if !matches!(facts, RemoteReply::Facts(facts) if facts.read_media) {
            return Err(Failure::not_run(format!("{to} needs a newer Fastctx to read media")));
        }
        let call = RemoteCall::ReadMedia { input, selection: Box::new(selection), accepts_audio };
        match link.call(&to.name, &account, Purpose::Hands, call).await.map_err(call_failure)?? {
            RemoteReply::Media(page) => page,
            _ => return Err(Failure::new(format!("{to} did not return a media page"))),
        }
    };
    node.residents.active(&resident)?;
    workbench::may_start(node, &about.acting, "codex", about.home.as_deref())?;
    if accepts_audio == Some(false) && page.wav.is_some() {
        return Err(Failure::not_run("the current Codex model does not accept audio; select one with audio input"));
    }
    page.model_accepts_audio = accepts_audio;
    Ok(page)
}

pub(crate) async fn decode(
    node: &Arc<Node>,
    input: Input,
    selection: Selection,
    accepts_audio: Option<bool>,
) -> Result<Box<Page>, Failure> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = tokio::time::timeout(Duration::from_secs(8), SLOTS.acquire())
        .await
        .map_err(|_| Failure::not_run("two media reads are already in progress on this computer"))?
        .map_err(|_| Failure::not_run("the media reader has stopped"))?;
    let (path, expected) = match input {
        Input::File { path } => (PathBuf::from(path), None),
        Input::Upload { mut receipt } => {
            if let Some(key) = receipt.original.as_deref() {
                let link = attachments::originals::link(node, key)?;
                fastctx_net::storage::files::locate(&link, &mut receipt).await?;
            }
            let cancel = crate::attachment_files::Cancel::default();
            let file = crate::attachment_files::resolve(node, (*receipt).into(), cancel.0.clone()).await?;
            (file.path, Some(file.snapshot))
        }
    };
    fastctx_hands::media::read(path, expected, selection, accepts_audio).await.map(Box::new).map_err(Failure::new)
}
