//! A script may fetch only an attachment delivered to its conversation.
//! The remote shell asks its home for one receipt, then reads the bytes
//! directly from the owner. No filesystem path is accepted from the script.

use super::*;
use fastctx_types::NoticeId;

pub(crate) async fn given(node: &Arc<Node>, resident: &ResidentId, id: &NoticeId) -> Result<Attachment, Failure> {
    node.residents.active(resident)?;
    if id.as_str().starts_with("sound-") && !crate::codex::sound::arriving(node, resident, id).await {
        return Err(Failure::not_run("this Sound result is still downloading; try again shortly"));
    }
    let (directory, wanted) = (node.world.conversation(resident), id.clone());
    let file = fastctx_platform::task::blocking(move || delivered::one(&directory, &wanted)).await.map_err(failure)?;
    node.residents.active(resident)?;
    file.ok_or_else(|| Failure::refused(format!("{id} is not an attachment of this conversation")))
}

pub(crate) async fn fetch(node: &Arc<Node>, owner: &Address, acting: &Acting, id: NoticeId) -> Result<String, Failure> {
    node.may_work_here(acting)?
        .then_some(())
        .ok_or_else(|| Failure::refused("this account cannot work on this computer"))?;
    let mut file = if node.is_me(&owner.machine) {
        given(node, &owner.resident, &id).await?
    } else {
        let call = RemoteCall::GivenAttachment { resident: owner.resident.clone(), id: id.clone() };
        match node
            .call(acting, &(&owner.machine).into(), Purpose::Agents, call)
            .await
            .map_err(fastctx_net::storage::upload_failure)??
        {
            RemoteReply::Uploaded(file) if file.id == id => file,
            _ => return Err(failure("the conversation did not return the requested attachment")),
        }
    };
    if let Some(key) = file.original.as_deref() {
        if !node.serves(acting, &key.account.hub, &key.account.account) {
            return Err(Failure::refused("this file belongs to another account"));
        }
        let link = originals::link(node, key)?;
        fastctx_net::storage::files::locate(&link, &mut file).await?;
    }
    let path = node.world.owner(&node.names(), owner).scratch().join(fastctx_types::session::attachments::place(&file));
    let missing = follow::bring(node, owner, acting, vec![file], None).await;
    if let Some(missing) = missing.first() {
        return Err(failure(missing.why.as_deref().unwrap_or("the file did not arrive")));
    }
    if !fastctx_platform::disk::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        return Err(failure(format!("the working copy of {id} is not available")));
    }
    Ok(crate::world::native(&path))
}

/// Older envelopes named a path directly. Keep a literal path usable,
/// but never transfer a previous attachment to an unrelated command.
pub(crate) fn paths(script: &str, files: Vec<Attachment>) -> Vec<Attachment> {
    if !script.contains("attachments/") && !script.contains("attachments\\") {
        return Vec::new();
    }
    let script = script.replace('\\', "/");
    files.into_iter().filter(|file| script.contains(&format!("attachments/{}/", file.id))).collect()
}

pub(crate) async fn for_script(node: &Arc<Node>, owner: Address, script: &str) -> Vec<Attachment> {
    if !script.contains("attachments/") && !script.contains("attachments\\") {
        return Vec::new();
    }
    let reading = node.clone();
    let files = fastctx_platform::task::blocking(move || follow::known(&reading, &owner)).await;
    paths(script, files)
}
