//! Send durable edits in order. A retry always consults its receipt before
//! publishing again, even if the previous reply never reached this machine.

use super::{intake, publication, state::Copy, sync};
use crate::Node;
use fastctx_net::link::{Link, Status};
use fastctx_platform::readings;
use fastctx_types::{
    history,
    replicas::{Document, Scope},
};
use futures_util::{StreamExt, stream};
use std::{collections::BTreeSet, sync::Arc};

/// Distinct files can make progress independently. Admission remains bounded
/// even when a full shelf was edited while offline.
pub(super) async fn retry(node: &Arc<Node>, link: &Arc<Link>, edits: BTreeSet<String>) -> Vec<(String, String)> {
    stream::iter(edits)
        .map(|id| async move {
            match retry_one(node, link, &id).await {
                Ok(()) => None,
                Err(error) => Some((id, error)),
            }
        })
        .buffer_unordered(4)
        .filter_map(std::future::ready)
        .collect()
        .await
}

async fn retry_one(node: &Arc<Node>, link: &Link, id: &str) -> Result<(), String> {
    let Some(slot) = node.replicas.state.get(id) else { return Ok(()) };
    let mut held = slot.lock().await;
    if held.pending.is_empty()
        || &held.account.hub != link.hub()
        || !node.replicas.state.get(id).is_some_and(|current| Arc::ptr_eq(&current, &slot))
        || matches!(link.status(), Status::Stopped { .. })
    {
        return Ok(());
    }
    // Only a current view can distinguish loss of access from a broken line.
    let view = crate::authorization::current_view(link).map_err(|error| error.to_string())?;
    if !view.shared_records
        || !sync::enabled(node, &held.account, &held.head.document)
        || super::deleted::document(node, &held.head.document)
        || publication::moved_away(node, &held.head.document)
        || sync::permitted(node, &held).is_err()
    {
        return Ok(());
    }

    let mut copy = held.clone();
    readings::counter("replicas.edits.retried").add(1);
    let result = flush(node, link, &mut copy, None).await;
    if held.pending.len() == copy.pending.len() {
        return result;
    }
    // Persist receipts first. A writer may have changed the file again
    // during the trip. Only replace the exact projection we took in.
    publication::save(node, &mut copy, false, None).await?;
    *held = copy;
    let text = sync::text(node, &held, held.effective()).await?;
    intake::write_back(node, &mut held, &text).await?;
    if result.is_ok() {
        readings::counter("replicas.edits.recovered").add(1);
        let version = held.head.version.map_or(String::new(), |v| format!(" as version {v}"));
        intake::tell(node, &held, format!("the waiting edits were synchronized{version}"));
    }
    node.memory_changed();
    if held.pending.is_empty() { Ok(()) } else { result }
}

async fn install(node: &Arc<Node>, copy: &mut Copy, taken: super::backend::Submitted) -> Result<(), String> {
    copy.body = sync::keep(node, copy, &taken.text).await?;
    copy.head = taken.head;
    copy.pending.remove(0);
    Ok(())
}

/// A new change made on the exact current body can use the hub's version
/// precondition immediately. No speculative pre-read is necessary. The
/// normal merge path resolves a mismatch or a previous uncertain result.
async fn direct(node: &Arc<Node>, link: &Link, copy: &mut Copy, fresh: &str) -> Result<(), String> {
    let [pending] = copy.pending.as_slice() else { return Ok(()) };
    if pending.id != fresh
        || pending.base != copy.head.version
        || pending.before != copy.body
        || copy.head.retired
        || copy.head.deleted
        || (copy.head.version.is_none() && matches!(copy.head.document, Document::History { .. }))
        || !sync::enabled(node, &copy.account, &copy.head.document)
    {
        return Ok(());
    }
    let text = sync::text(node, copy, &pending.text).await?;
    sync::permitted(node, copy)?;
    if let Some(taken) = super::backend::submit(link, copy, pending, text).await? {
        install(node, copy, taken).await?;
        readings::counter("replicas.edits.direct").add(1);
    }
    Ok(())
}

/// Sends the copy's waiting edits to its hub, oldest first. It changes the
/// copy in memory only: its caller keeps it, whether or not every edit went.
pub(super) async fn flush(node: &Arc<Node>, link: &Link, copy: &mut Copy, fresh: Option<&str>) -> Result<(), String> {
    if let Some(fresh) = fresh {
        direct(node, link, copy, fresh).await?;
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(55);
    while let Some(pending) = copy.pending.first().cloned() {
        if !sync::enabled(node, &copy.account, &copy.head.document) {
            return Err("notes synchronization is paused for this document".into());
        }
        sync::permitted(node, copy)?;
        if super::backend::accepted(link, copy, &pending).await? {
            sync::fetch(node, link, copy).await?;
            copy.pending.remove(0);
            continue;
        }
        // A new history name has no body yet; a catalog distinguishes absence from a failed read.
        let missing = if copy.head.version.is_none() && matches!(copy.head.document, Document::History { .. }) {
            match &copy.head.document {
                Document::History { scope: Scope::Project { town, .. }, name } => !link
                    .history_catalog(&copy.account.account, town)
                    .await?
                    .documents
                    .iter()
                    .any(|revision| revision.name == *name),
                Document::History { scope: Scope::Conversation { conversation }, name } => !link
                    .conversation_history_catalog(&copy.account.account, &conversation.address)
                    .await?
                    .documents
                    .iter()
                    .any(|revision| revision.name == *name),
                _ => false,
            }
        } else {
            false
        };
        if !missing {
            sync::fetch(node, link, copy).await?;
        }
        if copy.head.retired && !copy.head.deleted && !pending.offline {
            return reject(node, copy, "the document was retired; restore it in the app before editing").await;
        }
        // Edits of a document since deleted for good go with it, those made
        // offline too: the deletion was meant for good. Its file written
        // again after the deletion starts it anew.
        if copy.head.deleted && pending.base != copy.head.version {
            let deletion = copy.head.version;
            let why = "this history document was deleted; write its file again to start it anew";
            let (kept, dropped) =
                std::mem::take(&mut copy.pending).into_iter().partition(|pending| pending.base == deletion);
            copy.pending = kept;
            keep_dropped(node, copy, dropped, why).await;
            return Err(why.into());
        }
        // Nor are edits of a life of it before its last deletion merged into
        // the one written since.
        if let (Some(base), Some(version)) = (pending.base, copy.head.version)
            && base != version
            && let Some(first) = life_from(link, copy).await?
            && base < first
        {
            let why = "this history document was deleted and written anew since these edits; read it again";
            let (kept, dropped) = std::mem::take(&mut copy.pending)
                .into_iter()
                .partition(|pending| pending.base.is_none_or(|base| base >= first));
            copy.pending = kept;
            keep_dropped(node, copy, dropped, why).await;
            return Err(why.into());
        }
        if matches!(copy.head.document, Document::Plan { .. }) && copy.head.retired {
            return reject(node, copy, "this conversation's plan was deleted").await;
        }
        let hub = sync::text(node, copy, &copy.body.clone()).await?;
        let written = sync::text(node, copy, &pending.text).await?;
        let merged = match &pending.edit {
            None if pending.base.is_none()
                && pending.before.len == 0
                && copy.head.version.is_some()
                && matches!(copy.head.document, Document::History { .. }) =>
            {
                None
            }
            None => fastctx_net::plan_merge::try_merge(&sync::text(node, copy, &pending.before).await?, &hub, &written),
            Some(edit) => fastctx_hands::write::candidate::prepare(edit, Some(hub.as_bytes()))
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok()),
        };
        let mut text = match merged {
            Some(text) => text,
            None if pending.offline => written.clone(),
            None => {
                return reject(
                    node,
                    copy,
                    "the document changed elsewhere and these edits conflict; read the latest copy before editing again",
                )
                .await;
            }
        };
        let valid = match &copy.head.document {
            Document::Plan { .. } => fastctx_types::plan::validate(&text),
            Document::History { name, .. } => history::markdown::parse(name, &text).map(|_| ()),
        };
        if let Err(error) = valid {
            if pending.offline {
                text = written;
            } else {
                return reject(node, copy, &error).await;
            }
        }
        sync::permitted(node, copy)?;
        match super::backend::submit(link, copy, &pending, text).await? {
            Some(taken) => install(node, copy, taken).await?,
            None if tokio::time::Instant::now() >= deadline => {
                return Err("the document keeps changing; this edit remains pending".into());
            }
            None => {}
        }
    }
    Ok(())
}

/// The first version of the copy's history document since it was last
/// deleted for good; none for a plan.
async fn life_from(link: &Link, copy: &Copy) -> Result<Option<u64>, String> {
    let versions = match &copy.head.document {
        Document::History { scope: Scope::Project { town, .. }, name } => {
            link.history_read(&copy.account.account, town, name, None).await?.versions
        }
        Document::History { scope: Scope::Conversation { conversation }, name } => {
            link.conversation_history_read(&copy.account.account, &conversation.address, name, None).await?.versions
        }
        Document::Plan { .. } => return Ok(None),
    };
    Ok(versions.first().map(|revision| revision.version))
}

/// Drops the first waiting edit, which the hub will not take.
async fn reject(node: &Arc<Node>, copy: &mut Copy, reason: &str) -> Result<(), String> {
    let dropped = copy.pending.remove(0);
    keep_dropped(node, copy, vec![dropped], reason).await;
    Err(reason.into())
}

/// Keeps aside the edits `dropped`, which the hub will not take for
/// `reason`, that a person or another program made (`super::intake`): no
/// conversation's command waits to be told of them, so each is kept under
/// `world/unsaved/` and said. A conversation's own edit is told to it by the
/// command that made it.
async fn keep_dropped(node: &Arc<Node>, copy: &Copy, dropped: Vec<super::state::Pending>, reason: &str) {
    for pending in dropped.into_iter().filter(|pending| pending.author.host.is_none()) {
        let (world, id, path, text) = (node.world.clone(), copy.id(), copy.path.clone(), pending.text.clone());
        let kept = fastctx_platform::task::blocking(move || {
            let bytes = super::bodies::read(&world, &id, &text)?;
            super::intake::keep_aside(&world, &id, &path, bytes.as_bytes())
        })
        .await;
        let said = match kept {
            Ok(kept) => {
                format!("{}: not taken: {reason}; what was written is kept at {}", copy.path.display(), kept.display())
            }
            Err(error) => {
                format!("{}: not taken: {reason}; what was written could not be kept: {error}", copy.path.display())
            }
        };
        node.log.line(format_args!("{said}"));
        node.replicas.told.push(copy, said);
    }
}
