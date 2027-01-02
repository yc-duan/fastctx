//! File-only aliases for forks. The holder still has to find an exact
//! indexed pin and admit its current reader. No command, project or
//! conversation can be addressed through this table.
use super::*;
use fastctx_types::attachments::Attachment;

pub(crate) fn held(node: &Node, owner: &Address) -> bool {
    if super::here(node, owner) {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        !node.residents.knows(&owner.resident) && node.logins.inherited.lock().contains(owner)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub(crate) fn reader(node: &Node, file: &Attachment) -> Result<Option<ResidentId>, Failure> {
    let source = file.conversation();
    if node.residents.knows(&source.resident) || !held(node, source) {
        return Ok(None);
    }
    let reader = crate::attachments::lifetime::reader(node, file)?;
    if reader.is_none() && !node.is_me(&source.machine) {
        return Err(Failure::original_gone());
    }
    Ok(reader)
}

pub(crate) async fn holder(node: &Node, acting: &Acting, owner: &Address) -> Result<Written, Failure> {
    if (node.is_me(&owner.machine) && node.residents.knows(&owner.resident))
        || (!node.is_me(&owner.machine) && held(node, owner))
    {
        return Ok(node.machine().into());
    }
    fastctx_net::link::residence::receipt(&node.links(), acting, owner).await
}
