//! Verified references and the single small history image retained at home.

use super::*;

pub(crate) fn reference(
    node: &Node,
    resident: &ResidentId,
    wanted: &Attachment,
) -> Result<Option<Attachment>, Failure> {
    if let Some((original, _)) = super::forwarded::original(node, wanted)? {
        if original.conversation().resident != *resident {
            return Err(failure("the forwarded original belongs to another conversation"));
        }
        return Ok(Some(original));
    }
    super::index::reference(&node.world.conversation(resident), wanted).map_err(failure)
}

/// The small picture kept at home of an attachment whose original is kept
/// elsewhere. Its conversation deleted, a conversation forked from it keeps
/// the picture along with the attachment (`keep_inherited`, `hand_previews`),
/// and is asked: only the forks of that conversation, not every one here.
pub(crate) fn preview(node: &Node, wanted: &Attachment) -> Result<fastctx_types::thumbnail::Thumbnail, Failure> {
    let resident = &wanted.conversation().resident;
    let own = reference(node, resident, wanted).and_then(|kept| {
        kept.ok_or_else(|| failure("this attachment has no registered original"))?;
        read_json(&preview_in(node, resident, wanted))
    });
    let Err(missing) = own else { return own };
    for heir in forks_of(node, wanted.conversation()) {
        let path = preview_in(node, &heir, wanted);
        if fastctx_platform::disk::is_there(&path)
            && matches!(super::index::reference(&node.world.conversation(&heir), wanted), Ok(Some(_)))
            && let Ok(preview) = read_json(&path)
        {
            return Ok(preview);
        }
    }
    Err(missing)
}

/// The conversations here forked from `conversation`, archived ones too,
/// and those forked from them in turn: a fork of a fork holds what it
/// inherited as its parent did.
fn forks_of(node: &Node, conversation: &fastctx_types::Address) -> Vec<ResidentId> {
    if !crate::relocation::attachments::held(node, conversation) {
        return Vec::new();
    }
    let mut children: std::collections::HashMap<ResidentId, Vec<ResidentId>> = std::collections::HashMap::new();
    for one in node.residents.everyone() {
        if let Some(source) =
            one.about.forked_from.as_ref().filter(|source| crate::relocation::attachments::held(node, source))
        {
            children.entry(source.resident.clone()).or_default().push(one.id);
        }
    }
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::from([conversation.resident.clone()]);
    let mut next = vec![conversation.resident.clone()];
    while let Some(parent) = next.pop() {
        for child in children.remove(&parent).unwrap_or_default() {
            if seen.insert(child.clone()) {
                found.push(child.clone());
                next.push(child);
            }
        }
    }
    found
}

/// Gives the forks of `parent` the small pictures of its attachments kept
/// elsewhere that they hold too and have no picture of yet, as `parent` is
/// deleted: forks made before they kept their own (`keep_inherited`) would
/// lose them with it.
pub(crate) fn hand_previews(node: &Node, parent: &ResidentId) {
    let conversation = fastctx_types::Address { machine: node.machine(), resident: parent.clone() };
    let forks = forks_of(node, &conversation);
    if forks.is_empty() {
        return;
    }
    let Ok(listed) = listed(node, parent) else { return };
    for file in listed.iter().filter(|file| !crate::relocation::attachments::held(node, &file.owner)) {
        for fork in &forks {
            if matches!(super::index::reference(&node.world.conversation(fork), file), Ok(Some(_))) {
                copy_preview(node, parent, fork, file);
            }
        }
    }
}

/// Copies the small picture of `file` from `from`'s directory to `to`'s,
/// whole or not at all, where `to` has none yet.
fn copy_preview(node: &Node, from: &ResidentId, to: &ResidentId, file: &Attachment) {
    let (source, target) = (preview_in(node, from, file), preview_in(node, to, file));
    if !fastctx_platform::disk::is_there(&source) || fastctx_platform::disk::is_there(&target) {
        return;
    }
    let copied = target.parent().map(fastctx_platform::ensure_private_dir).transpose().and_then(|_| {
        let bytes = fastctx_platform::disk::read(&source)?;
        fastctx_platform::publish(&target, &bytes, fastctx_platform::Permissions::Private)
    });
    if let Err(error) = copied {
        node.log.line(format_args!("keeping a forked attachment's small picture: {error}"));
    }
}

fn preview_in(node: &Node, resident: &ResidentId, wanted: &Attachment) -> PathBuf {
    node.world.conversation(resident).attachments().join(wanted.id.as_str()).join("preview.json")
}

pub(crate) fn listed(node: &Node, resident: &ResidentId) -> Result<Vec<Attachment>, Failure> {
    super::index::listed(&node.world.conversation(resident)).map_err(failure)
}

#[derive(Default)]
pub(crate) struct Inherited {
    deliveries: Vec<(fastctx_types::NoticeId, Vec<Attachment>)>,
}

impl Inherited {
    /// Generated files were received under their own delivery identities.
    pub(crate) fn generated(&mut self, file: Attachment) {
        self.deliveries.push((file.id.clone(), vec![file]));
    }

    pub(crate) fn observe(&mut self, node: &Node, parent: &ResidentId, event: fastctx_types::session::SessionEvent) {
        use fastctx_types::session::{Happened, attachments::restore};
        let receipts = super::delivered::of(node, parent);
        for restored in restore(event, &receipts) {
            if let Happened::Heard { delivery: Some(id), message: Some(message), .. } = restored.happened
                && !message.attachments.is_empty()
            {
                self.deliveries.push((id, message.attachments));
            }
        }
    }

    pub(crate) fn keep(self, node: &Node, parent: &ResidentId, child: &ResidentId) -> Result<(), Failure> {
        keep_deliveries(node, parent, child, self.deliveries)
    }
}

pub(crate) fn inherit_envelopes(
    node: &Node,
    parent: &ResidentId,
    child: &ResidentId,
    envelopes: impl IntoIterator<Item = fastctx_types::session::attachments::Envelope>,
) -> Result<(), Failure> {
    let receipts = super::delivered::of(node, parent);
    let deliveries: Vec<_> = envelopes
        .into_iter()
        .map(|envelope| {
            let attached = envelope.attached(&receipts);
            (attached.delivery, attached.attachments)
        })
        .collect();
    keep_deliveries(node, parent, child, deliveries)
}

/// Keeps for `child` the files of the deliveries its history brings from
/// `parent`, and the receipts its host's record will name them by.
fn keep_deliveries(
    node: &Node,
    parent: &ResidentId,
    child: &ResidentId,
    deliveries: Vec<(fastctx_types::NoticeId, Vec<Attachment>)>,
) -> Result<(), Failure> {
    let retained: Vec<_> = deliveries.iter().flat_map(|(_, attachments)| attachments.iter().cloned()).collect();
    keep_inherited(node, parent, child, &retained)?;
    super::delivered::inherit(&node.world.conversation(child), deliveries).map_err(failure)
}

pub(super) fn keep_inherited(
    node: &Node,
    parent: &ResidentId,
    child: &ResidentId,
    retained: &[Attachment],
) -> Result<(), Failure> {
    node.residents.active(parent)?;
    if node.residents.deleted(child).is_some() || node.residents.is_deleting(child) {
        return Err(failure("the destination conversation was deleted before its attachments were inherited"));
    }
    super::index::inherit(&node.world.conversation(parent), &node.world.conversation(child), retained)
        .map_err(failure)?;
    #[cfg(target_os = "linux")]
    crate::login_transfer::inherit(node, parent, child, retained).map_err(failure)?;
    // The small picture of one kept elsewhere goes with it, so the fork shows
    // it after the conversation it came from is deleted.
    for file in retained.iter().filter(|file| !crate::relocation::attachments::held(node, &file.owner)) {
        copy_preview(node, parent, child, file);
    }
    Ok(())
}

pub(super) fn optional<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, Failure> {
    match fastctx_platform::disk::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(failure),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failure(error)),
    }
}
