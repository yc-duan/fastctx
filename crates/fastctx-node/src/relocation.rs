//! A handoff moves conversations, not machine identities. A former address
//! can name one particular conversation; it must never route a shell, a
//! pathname, or any other resident of the old machine to the new host.
pub(crate) mod attachments;
use crate::Node;
use fastctx_types::{
    Address, Call, MachineName, ResidentId,
    access::{Acting, Written},
    ipc::Failure,
};

/// Immutable receipts retain the exact address recorded by their writer.
/// The target verifies its own room-specific arrival at startup.
pub(crate) fn here(node: &Node, address: &Address) -> bool {
    if node.is_me(&address.machine) {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        crate::login_transfer::previous(node, address, None).is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub(crate) fn executor(node: &Node, owner: &Address, executor: &MachineName) -> bool {
    node.is_me(executor) || here(node, &Address { machine: executor.clone(), resident: owner.resident.clone() })
}

/// The bytes of a local job are read only in this resident's own folder.
/// A former absolute path can be a proof but never a file to open.
pub(crate) fn output(
    node: &Node,
    owner: &Address,
    job: &fastctx_types::JobId,
    ran: &MachineName,
    recorded: &std::path::Path,
    actual: &std::path::Path,
) -> bool {
    if recorded == actual {
        return true;
    }
    #[cfg(target_os = "linux")]
    if let Some(old) =
        crate::login_transfer::previous(node, &Address { machine: ran.clone(), resident: owner.resident.clone() }, None)
    {
        return recorded == fastctx_types::layout::WorldDir::under(&old).conversation(&owner.resident).job_output(job)
            && actual == node.world.conversation(&owner.resident).job_output(job);
    }
    let _ = (node, owner, job, ran);
    false
}

/// Resolve only a stale address. The activity feed avoids any extra round
/// trip in the normal case; it never grants a redirect. Only the account's
/// record names a successor, with normal admission there still required.
pub(crate) async fn destination(
    node: &Node,
    acting: &Acting,
    id: &ResidentId,
    at: &Written,
) -> Result<Written, Failure> {
    if node.is_here(at) && node.residents.knows(id) {
        return Ok(at.clone());
    }
    #[cfg(target_os = "linux")]
    {
        let address = Address { machine: at.name.clone(), resident: id.clone() };
        if crate::login_transfer::previous(node, &address, at.hub.as_ref()).is_some() {
            return Ok(Written { name: node.machine(), hub: at.hub.clone() });
        }
    }
    fastctx_net::link::residence::conversation(&node.links(), acting, id, at).await
}

pub(crate) async fn holder(node: &Node, acting: &Acting, owner: &Address) -> Result<Written, Failure> {
    destination(node, acting, &owner.resident, &Written::from(&owner.machine)).await
}

/// Apply this before admission, including on a reconnect of a long-lived
/// screen. No new conversation or host command is inferred from an alias.
pub(crate) async fn user_call(node: &Node, call: &mut Call) -> Result<(), Failure> {
    use fastctx_types::attachments::UploadTarget;
    use fastctx_types::file_search::{FileSearchRequest, FileSearchScope};
    let (id, at) = match call {
        Call::Talk { to: resident, machine: Some(at), .. }
        | Call::Watch { resident, machine: Some(at), .. }
        | Call::Collaboration { resident, machine: Some(at), .. }
        | Call::Stop { resident, machine: Some(at), .. }
        | Call::Manage { resident, machine: Some(at), .. }
        | Call::Offers { resident, machine: Some(at), .. }
        | Call::Goal { resident, machine: Some(at), .. }
        | Call::Desktop { resident, machine: Some(at), .. }
        | Call::Control { resident, machine: Some(at), .. }
        | Call::Composer { resident, machine: Some(at), .. }
        | Call::ItemDetail { resident, machine: Some(at), .. }
        | Call::AgentActivity { resident, machine: Some(at), .. }
        | Call::AttachmentPlaces { target: UploadTarget::Resident { resident }, machine: Some(at), .. }
        | Call::Upload { target: UploadTarget::Resident { resident }, node: Some(at), .. } => (&*resident, at),
        Call::Forget { resident, machine: at, .. } => (&*resident, at),
        Call::FindFiles {
            machine: Some(at),
            request: FileSearchRequest::Open { scope: FileSearchScope::Resident { resident, roots } },
        } if roots.is_empty() => (&*resident, at),
        Call::Timeline { machine: Some(at), request } => (request.resident(), at),
        Call::Lines { machine: Some(at), request: fastctx_types::lines::Request::Open { decoding, .. } } => {
            let Some((_, Some(archive))) = decoding.output() else { return Ok(()) };
            if at.name != archive.owner.machine {
                return Ok(());
            }
            (&archive.owner.resident, at)
        }
        Call::Upload { target: UploadTarget::Sent { machine, target, .. }, node: outer, .. }
        | Call::AttachmentPlaces { target: UploadTarget::Sent { machine, target, .. }, machine: outer, .. } => {
            let UploadTarget::Resident { resident } = target.as_ref() else { return Ok(()) };
            let resolved = destination(node, &Acting::Here, resident, machine).await?;
            if outer.as_ref() == Some(machine) {
                *outer = Some(resolved.clone());
            }
            *machine = resolved;
            return Ok(());
        }
        _ => return Ok(()),
    };
    *at = destination(node, &Acting::Here, id, at).await?;
    Ok(())
}
