//! A new fork does not move just because its parent moved. Remember only
//! former holders of the exact pins it inherited and register their route
//! before the parent (and its address record) can disappear.
use super::*;
use crate::Node;
use fastctx_types::{attachments::Attachment, ipc::Failure};

pub(crate) fn pin_parent(node: &Node, id: &ResidentId) -> Option<ResidentId> {
    node.logins.moved.lock().get(id).and_then(|a| a.file_parent.clone())
}

/// The parent is still held by the fork's management lease. The pin index
/// is the source of authority; a marker is only a transport coordinate.
pub(crate) fn inherit(node: &Node, parent: &ResidentId, child: &ResidentId, files: &[Attachment]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let Some(source) = node.logins.moved.lock().get(parent).cloned() else { return Ok(()) };
    let relevant = |p: &Attachment| {
        let owner = &p.owner;
        p.original.is_none()
            && ((owner.resident == *parent && source.prior.contains_key(&owner.machine))
                || source.inherited.contains(owner))
    };
    if !files.iter().any(relevant) {
        return Ok(());
    }
    let directory = node.world.conversation(child);
    let inherited: BTreeSet<_> = crate::attachments::index::listed(&directory)?
        .iter()
        .filter(|file| relevant(file))
        .map(|file| file.owner.clone())
        .collect();
    if inherited.is_empty() {
        return Ok(());
    }
    let (about, _) = node.residents.about(child).context("the fork is no longer available")?;
    ensure!(
        about.forked_from.as_ref().is_some_and(|a| a.resident == *parent && node.is_me(&a.machine)),
        "the attachment pins belong to a different fork"
    );
    let arrived = Arrival {
        id: child.clone(),
        born_at: about.born_at,
        operation: source.operation,
        hub: source.hub,
        prior: BTreeMap::new(),
        inherited: inherited.iter().cloned().collect(),
        file_parent: Some(parent.clone()),
    };
    let signer = SecretKey::load(&node.world.device_key())?;
    files::write(&directory.path().join("login-arrival.json"), &Signed::new(&signer, Domain::LoginArrival, &arrived))?;
    node.logins.inherited.lock().extend(inherited);
    node.logins.moved.lock().insert(child.clone(), arrived);
    Ok(())
}

pub(crate) async fn keep_readers(node: &Arc<Node>, parent: &ResidentId) -> Result<(), Failure> {
    let children: Vec<_> = {
        let all = node.logins.moved.lock();
        if !all.contains_key(parent) {
            return Ok(());
        }
        all.values().filter(|a| a.file_parent.as_ref() == Some(parent)).map(|a| a.id.clone()).collect()
    };
    for child in children {
        let Some((about, _)) = node.residents.about(&child) else { continue };
        if node.residents.is_deleting(&child) {
            continue;
        }
        crate::record_ownership::register(node, &child, &about.acting).await?;
    }
    Ok(())
}
