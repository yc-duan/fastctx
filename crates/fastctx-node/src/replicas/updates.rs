//! One coalescing worker per hub; a changed document never downloads its peers.

use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    AccountName,
    access::{HubAccount, HubId, TownId},
    account_records::Changed,
    replicas::Head,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Default)]
pub(crate) struct Updates(Mutex<BTreeMap<HubId, Pending>>);
#[derive(Default)]
struct Pending {
    all: bool,
    /// IDs only. A withdrawal or a newer edit can supersede this wake.
    edits: BTreeSet<String>,
    projects: BTreeSet<TownId>,
    topics: BTreeMap<(TownId, String), u64>,
    records: BTreeMap<(AccountName, String, String), Changed>,
    /// Documents a full synchronization could not bring up to date, by copy.
    documents: BTreeMap<String, (HubAccount, Head)>,
    wake: Arc<tokio::sync::Notify>,
}

pub(crate) enum Change {
    /// Every document of every account, listed again whole; said why, as
    /// counted (`replicas.all.asked.<why>`, and `replicas.all.done` for each
    /// listing it comes to).
    All(&'static str),
    Project(TownId),
    History {
        town: TownId,
        name: String,
        version: u64,
    },
    Record(Changed),
}

/// The edit itself is already durable. A previous attempt may have failed
/// without a disconnect or a new revision to wake ordinary replication.
pub(super) fn defer(node: &Arc<Node>, copy: &super::state::Copy) {
    let id = copy.id();
    fastctx_platform::readings::counter("replicas.edits.deferred").add(1);
    start(node, &copy.account.hub, true, |pending| {
        pending.edits.insert(id);
    });
}

/// Gives the documents a synchronization of `account` could not bring up to
/// date to this hub's worker, to try again on their own. What the first
/// failure was, if any.
pub(crate) fn retry_later(node: &Arc<Node>, account: &HubAccount, failed: Vec<(Head, String)>) -> Option<String> {
    let (first_head, first) = failed.first()?;
    // Which they are, and as which version each is held here: a summary that
    // names none tells no one what to look at.
    let named: Vec<String> = failed.iter().take(NAMED).map(|(head, _)| named(head)).collect();
    let more = failed.len().saturating_sub(NAMED);
    let error = format!(
        "{} documents not synchronized ({}{}); {}: {first}",
        failed.len(),
        named.join(", "),
        if more > 0 { format!(" and {more} more") } else { String::new() },
        named_first(first_head),
    );
    start(node, &account.hub, false, |pending| {
        for (head, _) in failed {
            pending.documents.insert(super::state::identity(account, &head), (account.clone(), head));
        }
    });
    Some(error)
}

/// How many of the documents not synchronized a summary names.
const NAMED: usize = 5;

/// A document as a summary names it, with the version held here.
fn named(head: &Head) -> String {
    use fastctx_types::replicas::{Document, Scope};
    let version = head.version.map_or_else(|| " (none held)".to_string(), |version| format!(" v{version}"));
    match &head.document {
        Document::Plan { owner } => format!("the plan of {}{version}", owner.resident),
        Document::History { scope: Scope::Conversation { conversation }, name } => {
            format!("note {name} of {}{version}", conversation.address.resident)
        }
        Document::History { scope: Scope::Project { name: project, .. }, name } => {
            format!("note {name} of project {project}{version}")
        }
    }
}

fn named_first(head: &Head) -> String {
    format!("the first, {}", named(head))
}

/// How long a listing of every document waits before it begins: a hub tells
/// of one conversation born twice over, its record changed and its list of
/// copies changed, a moment apart, and the two are one listing.
const ALL_GATHERS: std::time::Duration = std::time::Duration::from_millis(1500);

pub(crate) fn schedule(node: &Arc<Node>, hub: &HubId, change: Change) {
    start(node, hub, true, |pending| match change {
        Change::All(why) => {
            fastctx_platform::readings::counter_of("replicas.all.asked", why).add(1);
            pending.all = true;
        }
        Change::Project(project) => {
            pending.projects.insert(project);
        }
        Change::History { town, name, version } => {
            pending.topics.entry((town, name)).and_modify(|kept| *kept = (*kept).max(version)).or_insert(version);
        }
        Change::Record(change) => {
            pending
                .records
                .insert((change.account.clone(), change.metadata.kind.clone(), change.metadata.key.clone()), change);
        }
    });
}

/// Adds to the hub's pending work, starting its worker when none runs. A
/// running worker is woken only for news, not for work given back to it.
fn start(node: &Arc<Node>, hub: &HubId, news: bool, add: impl FnOnce(&mut Pending)) {
    let wake = {
        let mut updates = node.replicas.updates.0.lock();
        let running = updates.contains_key(hub);
        let pending = updates.entry(hub.clone()).or_default();
        add(pending);
        if running {
            if news {
                pending.wake.notify_one();
            }
            return;
        }
        pending.wake.clone()
    };
    let (node, hub) = (node.clone(), hub.clone());
    fastctx_platform::lasting::spawn(move || run(node.clone(), hub.clone(), wake.clone()));
}

async fn run(node: Arc<Node>, hub: HubId, wake: Arc<tokio::sync::Notify>) {
    let mut again = crate::again::Again::default();
    let mut previous = None;
    // Whether the listing of every document now asked for has waited for
    // the tellings that come with it.
    let mut gathered = false;
    loop {
        let Some(link) = node.link_of(&hub) else {
            node.replicas.updates.0.lock().remove(&hub);
            return;
        };
        if !gathered
            && !node.earlier.replicas_at_once()
            && node.replicas.updates.0.lock().get(&hub).is_some_and(|pending| pending.all)
        {
            gathered = true;
            tokio::time::sleep(ALL_GATHERS).await;
            continue;
        }
        let (edits, all, projects, topics, records, documents) = {
            let mut updates = node.replicas.updates.0.lock();
            let pending = updates.get_mut(&hub).expect("one worker owns the pending entry");
            if !pending.all
                && pending.edits.is_empty()
                && pending.projects.is_empty()
                && pending.topics.is_empty()
                && pending.records.is_empty()
                && pending.documents.is_empty()
            {
                updates.remove(&hub);
                return;
            }
            (
                std::mem::take(&mut pending.edits),
                std::mem::take(&mut pending.all),
                std::mem::take(&mut pending.projects),
                std::mem::take(&mut pending.topics),
                std::mem::take(&mut pending.records),
                std::mem::take(&mut pending.documents),
            )
        };
        let mut retry = Pending::default();
        let mut first = None;
        if !edits.is_empty() {
            let failed = super::submissions::retry(&node, &link, edits).await;
            for (id, error) in failed {
                retry.edits.insert(id);
                first.get_or_insert(error);
            }
        }
        if all {
            gathered = false;
            match super::sync::all(&node, &link).await {
                Ok(()) => fastctx_platform::readings::counter("replicas.all.done").add(1),
                Err(error) => {
                    retry.all = true;
                    first.get_or_insert(error);
                }
            }
        }
        if !all || retry.all {
            for project in projects {
                if let Err(error) = super::sync::project(&node, &link, &project).await {
                    retry.projects.insert(project);
                    first = first.or(Some(error));
                }
            }
            for ((town, name), version) in topics {
                if let Err(error) = super::sync::topic(&node, &link, &town, &name, version).await {
                    retry.topics.insert((town, name), version);
                    first = first.or(Some(error));
                }
            }
            for (key, record) in records {
                if let Err(error) = super::sync::record(&node, &link, &record).await {
                    retry.records.insert(key, record);
                    first = first.or(Some(error));
                }
            }
        }
        for (id, (account, head)) in documents {
            if let Err(error) = super::sync::apply(&node, &link, &account, head.clone()).await {
                retry.documents.insert(id, (account, head));
                first = first.or(Some(error));
            }
        }
        let Some(error) = first else {
            previous = None;
            again.reset();
            continue;
        };
        if previous.as_ref() != Some(&error) {
            node.log.line(format_args!("synchronizing document replicas: {error}"));
            previous = Some(error);
        }
        {
            let mut updates = node.replicas.updates.0.lock();
            let pending = updates.get_mut(&hub).expect("worker entry");
            pending.all |= retry.all;
            pending.edits.extend(retry.edits);
            pending.projects.extend(retry.projects);
            for (key, version) in retry.topics {
                pending.topics.entry(key).and_modify(|kept| *kept = (*kept).max(version)).or_insert(version);
            }
            for (key, old) in retry.records {
                pending.records.entry(key).or_insert(old);
            }
            for (key, document) in retry.documents {
                pending.documents.entry(key).or_insert(document);
            }
        }
        let mut ways = node.ways.subscribe();
        tokio::select! { () = tokio::time::sleep(again.next()) => {}, () = wake.notified() => {}, _ = ways.changed() => {} }
    }
}
