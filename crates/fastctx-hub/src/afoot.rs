//! What is afoot on each machine (`world-network.md`, 近况): the latest each
//! machine told, kept in memory, and passed on to every member that reads
//! it as that member may see it, as changes. None of it is written down: it
//! is the moment, not a record. A machine that goes offline leaves its last
//! behind, shown as it was, until it tells anew or leaves the hub.
//!
//! A member sees what works for an account logged in on it, whatever the
//! machine, and nothing that works only for other accounts, the super
//! administrator included. The machine's owner is also told how many agents
//! are at work or waiting on it, whosever they are, save those of its
//! logins assisting other accounts there (`world-gui.md`, 机器页).
//!
//! Each session of a member is first told of every machine it sees that has
//! told anything, even of nothing there for it, so what it kept from an
//! earlier session is replaced; then of each change. What members logged in
//! to the same accounts see of a machine is the same, so it is worked out
//! once for them all and kept once.

#[cfg(feature = "change-drill")]
pub(crate) mod change_probe;
mod publishing;
mod state;
pub(crate) use state::Afoots;
mod visibility;
pub(crate) use publishing::start;
use visibility::{seen, sees};

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use fastctx_types::town::{Afoot, AfootChange, AfootJob, AfootResident, AfootSeen};
use fastctx_types::{AccountName, MachineName, ResidentId};

use crate::Hub;
use fastctx_net::afoot::isolation::{self, Previous, Problems};

/// Schedules a fresh projection after the committed directory changes.
pub(crate) fn directory_changed(hub: &Hub) {
    hub.afoots.publishing.all();
}

/// What one session of a member was told, machine by machine.
struct Shown {
    generation: u64,
    /// It has not been told of every machine yet.
    fresh: bool,
    machines: HashMap<MachineName, Arc<Seen>>,
    rejected: HashMap<MachineName, Problems>,
}

/// What a member was told of one machine.
#[derive(Default, PartialEq)]
struct Seen {
    afoot: Arc<AfootSeen>,
    busy: Option<u32>,
}

/// Whose telling is brought up to date, of which machines.
#[derive(Clone, Copy)]
enum Scope<'a> {
    /// Every session's, of every machine: who sees what may have changed.
    All,
    /// New readers need every visible machine; returning readers only the
    /// changed ones. Both use the same projections in a single pass.
    Changes { sessions: &'a HashSet<MachineName>, machines: &'a HashSet<MachineName> },
}

/// `machine` told how what is afoot on it changed.
pub(crate) fn heard(
    hub: &Hub,
    machine: &MachineName,
    key: fastctx_net::sign::PublicKey,
    mut change: AfootChange<AfootResident, AfootJob>,
) {
    fastctx_net::afoot::bounded::change(&mut change);
    born_keys(hub, machine, &mut change.residents);
    {
        let store = hub.store();
        if store.indexed().member(machine).is_none_or(|member| member.key != key) {
            return;
        }
        let member = hub.afoots.member(key, store.sequence);
        let mut status = member.lock();
        let state::Status { told, prior, rejected } = &mut *status;
        isolation::apply(Arc::make_mut(told), prior, change, rejected, |reason| {
            hub.log.line(format_args!("from {machine}: {reason}"))
        });
    }
    hub.afoots.publishing.request(machine);
}

/// Seals each conversation's birth as the hub knows it: the registered
/// birth, or for one not registered yet, the telling machine as it is now
/// when it was born there; none otherwise. The seal, not the machine's name,
/// says who holds it (`owned_records::born_on`). The account that opened it
/// goes first among those it works for: it is who others are told opened it.
fn born_keys(hub: &Hub, machine: &MachineName, residents: &mut [AfootResident]) {
    if residents.iter().all(|resident| resident.shared_on.is_none() && resident.resident.former_hosts.is_none()) {
        return;
    }
    let store = hub.store();
    let directory = &store.book.directory;
    let owners = hub.account_records.owners.lock();
    let device = std::sync::OnceLock::new();
    for resident in residents {
        resident.born_seal = None;
        if resident.shared_on.is_none() && resident.resident.former_hosts.is_none() {
            continue;
        }
        let address = fastctx_types::Address { machine: machine.clone(), resident: resident.resident.about.id.clone() };
        let record = owners.at(directory, &address);
        // Do not forward a node's claimed aliases. Confirm the handoff,
        // canonical host and device against the committed record here.
        if resident.resident.former_hosts.take().is_some()
            && let Some(owner) = record
            && directory.same(&owner.address.machine, machine)
            && let Some(arrival) = &owner.arrival
            && arrival.file_parent.is_none()
            && !owner.previous.is_empty()
            && resident.accounts.contains(&owner.account)
            && device.get_or_init(|| directory.member(machine).map(fastctx_net::storage::id)).as_ref()
                == Some(&arrival.device)
        {
            resident.resident.former_hosts = Some(Box::new(fastctx_types::town::FormerHosts {
                hub: store.hub.id.clone(),
                names: owner.previous.clone(),
            }));
        }
        let Some(born) = resident.shared_on.clone() else { continue };
        resident.born_seal = match record {
            Some(conversation) => {
                if let Some(at) = resident.accounts.iter().position(|account| *account == conversation.account) {
                    resident.accounts[..=at].rotate_right(1);
                }
                conversation
                    .shared_on
                    .as_ref()
                    .is_some_and(|shared| directory.same(shared, &born))
                    .then(|| conversation.born_seal.clone())
                    .flatten()
            }
            None if directory.same(&born, machine) => {
                directory.member(machine).and_then(fastctx_net::record_ownership::seal)
            }
            None => None,
        };
    }
}

/// Tells every member what changed in what it may see, after the directory
/// changed who sees what.
pub(crate) fn settle(hub: &Hub) {
    hub.afoots.publishing.all();
}

/// A new reader needs a baseline. A departing one releases its baseline
/// even when no directory changes follow.
pub(crate) fn session_changed(hub: &Hub, name: &MachineName) {
    hub.afoots.publishing.session_changed(name);
}

/// Only the projection from this source can change when a conversation is
/// hidden or restored. Resolve a rename before selecting its audience.
pub(crate) fn source_changed(hub: &Hub, machine: &MachineName) {
    hub.afoots.publishing.request(hub.store().indexed().canonical(machine));
}

/// The accounts the conversation at `conversation` works for, as its
/// machine last told: `None` when it told nothing of it.
pub(crate) fn owned_by(hub: &Hub, conversation: &fastctx_types::Address, account: &AccountName) -> Option<bool> {
    let store = hub.store();
    let key = store.indexed().member(&conversation.machine)?.key;
    let snapshot = hub.afoots.get(&key)?;
    let resident = snapshot.residents.get(&conversation.resident)?;
    let directory = &store.book.directory;
    Some(fastctx_net::record_ownership::allows(
        directory,
        account,
        &resident.accounts,
        resident
            .shared_on
            .as_ref()
            .filter(|born| crate::owned_records::born_there(directory, born, resident.born_seal.as_deref())),
    ))
}

/// Tells each member reading what is afoot what changed in `scope`.
fn tell(hub: &Hub, shown: &mut HashMap<MachineName, Shown>, scope: Scope<'_>) {
    let store = hub.store();
    let directory = store.indexed();
    let names: Vec<_> = match scope {
        Scope::All => {
            hub.afoots.retain(&directory, store.sequence);
            hub.sessions().keys().cloned().collect()
        }
        Scope::Changes { sessions, machines } => {
            let mut names =
                if machines.is_empty() { BTreeSet::new() } else { store.audience.readers_of(&directory, machines) };
            names.extend(sessions.iter().cloned());
            names.into_iter().collect()
        }
    };
    let readers: Vec<_> = names
        .into_iter()
        .filter_map(|name| {
            let reader = hub
                .sessions()
                .get(&name)
                .filter(|session| {
                    session.afoot && directory.member(&name).is_some_and(|member| member.key == session.key)
                })
                .map(|session| (name.clone(), session.generation, session.out.clone(), session.replicated_records));
            if reader.is_none() {
                shown.remove(&name);
            }
            reader
        })
        .collect();
    if matches!(scope, Scope::All) {
        let live: HashSet<_> = readers.iter().map(|(name, ..)| name).collect();
        shown.retain(|name, _| live.contains(name));
    }
    if readers.is_empty() {
        return;
    }
    let hidden = crate::forget::hidden(&store);
    // While sealed, no machine receives another machine's activity.
    let sealed = hub.assets.sealed().is_some();
    let mut groups = HashMap::new();
    let mut projected = HashMap::new();
    let mut sources: HashMap<MachineName, Option<Arc<Afoot>>> = HashMap::new();
    for (reader, generation, out, replicated_records) in readers {
        let current = shown.entry(reader.clone()).or_insert_with(|| Shown {
            generation,
            fresh: true,
            machines: HashMap::new(),
            rejected: HashMap::new(),
        });
        if current.generation != generation {
            *current = Shown { generation, fresh: true, machines: HashMap::new(), rejected: HashMap::new() };
        }
        let logins = directory.member(&reader).map(|member| member.logins.clone()).unwrap_or_default();
        let next = groups.len();
        let group = *groups.entry((logins.clone(), replicated_records)).or_insert(next);
        let machines: HashSet<_> = match scope {
            // Of what changed, what it may see or was told of, walked from
            // whichever side is smaller: each reader walking every change made
            // a pass quadratic when thousands of machines told anew at once,
            // as they do coming back after the hub starts again.
            Scope::Changes { machines: changed, .. } if !current.fresh => {
                if changed.len() <= visibility::reach(&directory, &logins) {
                    changed
                        .iter()
                        .filter(|machine| current.machines.contains_key(*machine) || sees(&directory, &logins, machine))
                        .cloned()
                        .collect()
                } else {
                    visibility::candidates(&directory, &logins)
                        .into_iter()
                        .chain(current.machines.keys().cloned())
                        .filter(|machine| changed.contains(machine))
                        .collect()
                }
            }
            _ => visibility::candidates(&directory, &logins)
                .into_iter()
                .chain(current.machines.keys().cloned())
                .collect(),
        };
        for machine in machines {
            if machine == reader {
                continue;
            }
            let projection = projected.entry((group, machine.clone())).or_insert_with(|| {
                if sealed || !sees(&directory, &logins, &machine) {
                    return None;
                }
                let source = sources
                    .entry(machine.clone())
                    .or_insert_with(|| directory.member(&machine).and_then(|member| hub.afoots.get(&member.key)));
                source.as_ref().map(|source| {
                    let candidate =
                        seen(&directory, &logins, &machine, source, hidden.get(&machine), replicated_records);
                    let fits = isolation::fits(&candidate.afoot);
                    (Arc::new(candidate), fits)
                })
            });
            let before = current.machines.get(&machine);
            let now = match projection {
                Some((candidate, false)) => {
                    let mut after = candidate.afoot.clone();
                    let rejected = isolation::state(Arc::make_mut(&mut after), before.map(|before| &*before.afoot));
                    isolation::report(current.rejected.entry(machine.clone()).or_default(), rejected, |reason| {
                        hub.log.line(format_args!("from {machine} to {reader}: {reason}"))
                    });
                    Some(Arc::new(Seen { afoot: after, busy: candidate.busy }))
                }
                Some((candidate, true)) => {
                    current.rejected.remove(&machine);
                    Some(candidate.clone())
                }
                None => None,
            };
            match (before, &now) {
                (None, None) => continue,
                (Some(was), Some(now)) if Arc::ptr_eq(was, now) || was == now => continue,
                _ => {}
            }
            let previous = before.map(|seen| seen.afoot.clone());
            let after = now.as_ref().map(|seen| seen.afoot.clone()).unwrap_or_default();
            let busy = now.as_ref().and_then(|seen| seen.busy);
            if out.afoot(machine.clone(), previous, after, busy).is_err() {
                continue;
            }
            match now {
                Some(now) => {
                    current.machines.insert(machine, now);
                }
                None => {
                    current.machines.remove(&machine);
                    current.rejected.remove(&machine);
                }
            }
        }
        if current.fresh {
            out.afoot_started();
            current.fresh = false;
        }
    }
}
