//! Named context shared by both hosts. Setting a block never starts a turn.

mod archived;
pub(crate) mod blocking;
pub(crate) mod dependencies;
pub(crate) mod input;
pub(crate) mod invalidations;
mod directories;
pub(crate) mod memory;
#[cfg(feature = "storage-drill")]
pub(crate) mod migration_drill;
pub(crate) mod parts;
mod projection;
mod projects;
mod reading;
pub(crate) mod records;
pub(crate) mod routes;
pub(crate) mod sources;
mod storage;
pub(crate) mod turn;
mod updates;
pub(crate) mod words;
pub(crate) use invalidations::request_plan;
pub(crate) use updates::{Updates, refresh, refresh_later, start, told};

use crate::Node;
use fastctx_types::{Address, ResidentId};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::Path};

/// Origin and delivery policy for a replacement. `by` suppresses an echo to
/// that resident. `full = false` sends only `fact` on an ordinary change;
/// initial instructions and compaction recovery still include the full text.
pub struct Change<'a> {
    pub by: Option<&'a Address>,
    /// A provider revision, also returned with delivery acknowledgements.
    pub version: &'a str,
    pub fact: &'a str,
    pub full: bool,
}

/// Revisions actually included in one tool response or opening instructions.
/// An acknowledgement from before a compaction cannot advance the new epoch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    epoch: u64,
    revisions: BTreeMap<String, u64>,
    versions: BTreeMap<String, String>,
    #[serde(skip)]
    reserved: bool,
    #[serde(skip)]
    shown: std::ops::Range<usize>,
}

impl Receipt {
    pub(crate) fn revision(&self, name: &str) -> Option<u64> {
        self.revisions.get(name).copied()
    }

    pub(crate) fn version(&self, name: &str) -> Option<&str> {
        self.versions.get(name).map(String::as_str)
    }

    pub(crate) fn preceded_by_identity(&mut self) {
        self.shown.start += 1;
        self.shown.end += 1;
    }
}

/// The context each answer or turn's words hold, by conversation and epoch
/// (`reserve`), and the reading of it: one reader of a conversation's
/// context at a time reads it and holds it, so that what one reads is never
/// older than what another told and acknowledged meanwhile (`collecting`).
#[derive(Default)]
pub(crate) struct Deliveries(
    fastctx_platform::sync::Mutex<std::collections::BTreeSet<(ResidentId, u64)>>,
    tokio::sync::Notify,
    crate::leases::Registry<ResidentId, fastctx_platform::doing::Mutex<()>>,
);

/// The lock under which a conversation's context is read for an answer or
/// a turn's words and held for them.
pub(crate) fn collecting(
    node: &Node,
    id: &ResidentId,
) -> crate::leases::Lease<ResidentId, fastctx_platform::doing::Mutex<()>> {
    node.context_deliveries.2.get_or_insert_with(id, || crate::ranked::collecting(id))
}

/// Replaces a named block; empty text removes it. Text is capped at 16 KiB
/// with an explicit truncation notice. Up to eight blocks fit in one reply.
/// Callers must hold the conversation's management gate across source reads
/// and this update, or otherwise serialize their source's revision order.
pub(crate) fn set(node: &Node, id: &ResidentId, name: &str, text: &str, change: Change<'_>) -> io::Result<()> {
    node.residents.active(id).map_err(|error| io::Error::other(error.message))?;
    storage::set(&node.world, id, name, text, change)
}

/// Removes a named block from a conversation that still has its record here,
/// an archived one included. A deleted conversation has nothing left to clear.
/// Sets a block that holds an account's record (the plan, the skills): on
/// this disk for a conversation working for this computer's own accounts,
/// whose disk it is, and only in memory for one assisting another account,
/// whose things never land on the owner's disk (`world-placement.md`, 一条规则).
/// While the account's view has not come it is held in memory.
pub(crate) fn set_account(node: &Node, id: &ResidentId, name: &str, text: &str, change: Change<'_>) -> io::Result<()> {
    if matches!(name, "history" | "memory") || crate::assists::host::kept(node, id).ok().flatten() == Some(true) {
        return storage::set_memory(node, id, name, text, change);
    }
    let Some((about, _)) = node.residents.about(id) else {
        return storage::set(&node.world, id, name, text, change);
    };
    if crate::assists::assisting_known(node, &about.acting).unwrap_or(true) {
        return storage::set_memory(node, id, name, text, change);
    }
    set(node, id, name, text, change)
}

pub(crate) fn clear(node: &Node, id: &ResidentId, name: &str, change: Change<'_>) -> io::Result<()> {
    if node.residents.about(id).is_none() {
        return Err(io::Error::other(format!("no resident {id} lives here")));
    }
    storage::set(&node.world, id, name, "", change)
}

pub(crate) use sources::{map, plan, plan_unavailable, prepare, refresh_local_now};

/// The latest prepared source version, which may not have been acknowledged yet.
pub(crate) fn current_version(rows: &crate::records::Rows<'_>, name: &str) -> fastctx_storage::Result<Option<String>> {
    storage::current_version(rows, name)
}

/// The revision the current context epoch records as heard, in the caller's transaction.
pub(crate) fn seen_revision(rows: &crate::records::Rows<'_>, name: &str) -> fastctx_storage::Result<Option<u64>> {
    storage::seen_revision(rows, name)
}

/// Moves the account blocks of conversations known to assist another account
/// off this disk; the owner's own keep theirs here (`set_account`).
pub(crate) fn migrate(node: &Node) {
    for resident in node.residents.everyone() {
        if !crate::assists::assisting_known(node, &resident.about.acting).unwrap_or(false) {
            continue;
        }
        if let Err(error) = storage::migrate(node, &resident.id) {
            node.log.line(format_args!("moving {}'s record projections to memory: {error}", resident.id));
        }
    }
}

pub(crate) async fn instructed(
    node: &std::sync::Arc<Node>,
    id: &ResidentId,
    heard: &crate::residents::Heard,
) -> io::Result<()> {
    let heard = heard.clone();
    blocking::with(node, id, move |node, id| {
        if let Some(receipt) = &heard.context {
            storage::instructed(&node.world, id, receipt)?;
            sources::observed(node, id, receipt)?;
        }
        Ok(())
    })
    .await
}

/// The blocks a conversation holds now, as one text, and their receipt: what
/// a host given its instructions anew is told, read without asking anyone.
pub(crate) async fn current(
    node: &std::sync::Arc<Node>,
    id: &ResidentId,
) -> Result<(String, Receipt), fastctx_types::ipc::Failure> {
    blocking::with(node, id, |node, id| {
        if let Some((about, town)) = node.residents.about(id) {
            crate::memories::project(node, id, town.as_ref(), &about.acting)?;
        }
        storage::opening(&node.world, id, &node.context_bodies)
    })
        .await
        .map_err(crate::record_migration::failure)
}

pub(crate) fn compacted(node: &Node, id: &ResidentId, marker: &str) -> io::Result<()> {
    storage::compacted(&node.world, id, marker)
}

pub(crate) fn forked(node: &Node, id: &ResidentId) -> io::Result<()> {
    storage::forked(&node.world, id)
}

pub(crate) fn collect(node: &Node, id: &ResidentId) -> io::Result<(Vec<String>, Receipt)> {
    let withheld = withheld(node, id)?;
    let me = Address { machine: node.machine(), resident: id.clone() };
    storage::collect(&node.world, &me, &node.context_bodies, &withheld)
}

/// The blocks the context read now leaves out, where its refresh goes on in
/// the background (`refresh_later`): history no longer offered is cleared at
/// once, as its refresh would clear it, and history whose sources changed
/// waits for its refresh, so that what may no longer be told is not told
/// again meanwhile. None where reading holds the conversation alone, after
/// a refresh of its own (`collect_held`).
fn withheld(node: &Node, id: &ResidentId) -> io::Result<Vec<&'static str>> {
    if node.earlier.collect_held() {
        return Ok(Vec::new());
    }
    let Some((about, _)) = node.residents.about(id) else { return Ok(Vec::new()) };
    if !crate::history::offered::to(node, &about) {
        if node.context_bodies.has_text(id, "history") {
            let change = Change { by: None, version: "", fact: "History is off for this conversation.", full: false };
            set_account(node, id, "history", "", change)?;
        }
        // A refresh begun before may write its catalog back after it was
        // cleared: none of it goes out while history is off, the earlier
        // releases' map included.
        return Ok(if node.context_bodies.has_text(id, "history") { vec!["history", "map"] } else { vec!["map"] });
    }
    Ok(if updates::stale(node, id, parts::Part::History) { vec!["history", "map"] } else { Vec::new() })
}

/// Reserve only after every fallible part of reply collection has completed.
/// A concurrent answer omits these blocks and cannot acknowledge them.
pub(crate) fn reserve(
    node: &Node,
    id: &ResidentId,
    heard: &mut crate::residents::Heard,
) -> Option<std::ops::Range<usize>> {
    let receipt = heard.context.as_mut()?;
    if receipt.shown.is_empty() {
        return None;
    }
    if !node.context_deliveries.0.lock().insert((id.clone(), receipt.epoch)) {
        let shown = receipt.shown.clone();
        heard.context = None;
        return Some(shown);
    }
    receipt.reserved = true;
    None
}

/// The context the first words of a turn carry, held as an answer holds what
/// it carries (`reserve`) until this is dropped: an answer of the turn leaves
/// it out meanwhile, and the turn acknowledges it as its words go in.
pub(crate) struct Opening {
    node: std::sync::Arc<Node>,
    key: (ResidentId, u64),
}

impl Opening {
    /// Lets go of what the turn's words held, once they went in, under the
    /// lock answers read the context under: an answer that read it before
    /// the turn acknowledged it then holds none of it after.
    pub(crate) async fn release(self) {
        let collecting = collecting(&self.node, &self.key.0);
        let _collecting = collecting.lock().await;
        drop(self);
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.node.context_deliveries.0.lock().remove(&self.key);
        self.node.context_deliveries.1.notify_waiters();
    }
}

/// Holds `receipt` for the first words of a turn of `id`; None where an
/// answer holds the context already. Called holding `collecting`.
pub(crate) fn reserve_opening(node: &std::sync::Arc<Node>, id: &ResidentId, receipt: &Receipt) -> Option<Opening> {
    let key = (id.clone(), receipt.epoch);
    node.context_deliveries.0.lock().insert(key.clone()).then(|| Opening { node: node.clone(), key })
}

/// Waits at most `within` for an answer of `id` to let go of the context
/// it holds.
pub(crate) async fn released(node: &Node, id: &ResidentId, within: std::time::Duration) {
    let released = node.context_deliveries.1.notified();
    if !node.context_deliveries.0.lock().iter().any(|(held, _)| held == id) {
        return;
    }
    let _ = tokio::time::timeout(within, released).await;
}

/// A failed transport leaves the revisions unheard and releases its reservation.
pub(crate) fn release(node: &Node, id: &ResidentId, heard: &crate::residents::Heard) {
    if let Some(receipt) = &heard.context
        && receipt.reserved
    {
        node.context_deliveries.0.lock().remove(&(id.clone(), receipt.epoch));
        node.context_deliveries.1.notify_waiters();
    }
}

pub(crate) fn acknowledge(node: &Node, id: &ResidentId, heard: &mut crate::residents::Heard) -> io::Result<()> {
    if let Some(receipt) = &heard.context
        && let Some(accepted) = storage::acknowledge(&node.world, id, receipt)?
    {
        sources::observed(node, id, &accepted)?;
    }
    release(node, id, heard);
    if let Some(receipt) = &mut heard.context {
        receipt.reserved = false;
    }
    Ok(())
}

/// The plugin reads the canonical per-block files through this private pointer.
/// No body is copied to a second place that could lag after a failed refresh.
pub(crate) fn hand_to_session(node: &Node, id: &ResidentId, session: &Path) -> io::Result<()> {
    storage::initialize(&node.world, id)?;
    let path = session.join("context.json");
    let bytes = serde_json::to_vec(&serde_json::json!({
        "directory": storage::directory(&node.world, id),
        "state": storage::state_path(&node.world, id),
        "memory": true,
    }))
    .map_err(io::Error::other)?;
    match fastctx_platform::disk::read(&path) {
        Ok(kept) if kept == bytes => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    // Initialization repairs any durable dirty intent. A new pointer also
    // checks the full projection before the plugin can use it.
    records::repair(&node.world, id)?;
    fastctx_platform::publish(&path, &bytes, fastctx_platform::Permissions::Private)
}

/// What the plugin reports a session's model holds: the block versions a
/// fresh first message read, or, after Claude Code compacted the
/// conversation, those of the read its new first message was built from,
/// with `compacted` naming that compaction.
#[derive(Deserialize)]
struct PluginHeard {
    #[serde(flatten)]
    receipt: Receipt,
    #[serde(default)]
    compacted: Option<String>,
}

/// A prompt.context rebuild actually read these block versions. This is also
/// consumed before a plan command so its compare-and-swap uses what was shown.
pub(crate) fn plugin_heard(node: &Node, id: &ResidentId) -> io::Result<()> {
    let Some((about, _)) = node.residents.about(id) else { return Ok(()) };
    if about.host.agent.as_str() != "claude" {
        return Ok(());
    }
    let Some(session) = about.session else { return Ok(()) };
    let path = fastctx_hosts::claude::exchange::sessions(node.world.path()).join(session).join("context-heard.json");
    let heard: PluginHeard = match fastctx_platform::disk::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let accepted = match &heard.compacted {
        Some(compaction) => storage::reopened(&node.world, id, compaction, &heard.receipt)?,
        None => storage::acknowledge(&node.world, id, &heard.receipt)?,
    };
    if let Some(accepted) = accepted {
        sources::observed(node, id, &accepted)?;
    }
    Ok(())
}

pub(crate) fn initialized(node: &Node, id: &ResidentId) -> io::Result<bool> {
    records::initialized(&node.world, id)
}

/// A native compaction observation and its context epoch advance together.
pub(crate) fn native_observed(
    node: &Node,
    id: &ResidentId,
    observed: serde_json::Value,
    marker: Option<String>,
) -> io::Result<()> {
    let changed = marker.is_some();
    records::commit(
        &node.world,
        id,
        2048,
        projection::Selection::State,
        |_| {
            if changed {
                node.residents.restore_opening_heard(id);
            }
        },
        move |rows| {
            if let Some(marker) = marker {
                storage::reset_in(rows, &marker)?;
            }
            rows.put("native-context", "current", &observed)
        },
    )
}
