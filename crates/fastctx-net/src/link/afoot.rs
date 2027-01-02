//! What is afoot on this machine, told to the hub, and on the others, as the
//! hub tells it (`world-network.md`, 近况). Only what changed goes either
//! way: each session is first told all of it, then each change.
//!
//! What the hub told of the other machines stays when the line goes down,
//! to be shown as it last was; on the next session the hub tells all of it
//! again, machine by machine.

use fastctx_platform::sync::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;

use fastctx_types::MachineName;
use fastctx_types::town::{Afoot, AfootChange, AfootSeen, ResidentNow, RunningJob};

use super::Inner;
use crate::wire::Up;

impl super::Link {
    /// Fast path for a call to a resident still advertised at the given
    /// location. A negative answer is not evidence of deletion.
    pub fn reports_resident(&self, machine: &MachineName, id: &fastctx_types::ResidentId) -> bool {
        self.inner.afoots.elsewhere.lock().get(machine).is_some_and(|known| known.seen.residents.contains_key(id))
    }
}

#[derive(Default)]
pub(crate) struct Afoots {
    here: Mutex<Here>,
    changes: std::sync::OnceLock<tokio::sync::broadcast::Sender<(MachineName, Option<fastctx_types::ResidentId>)>>,
    elsewhere: Mutex<BTreeMap<MachineName, Elsewhere>>,
    /// The connection that last told of each machine: one told of only on
    /// an earlier one, and not again (its assets sealed, or no longer seen
    /// whole), stays shown as it was, but is not taken as what holds now.
    told: Mutex<std::collections::HashMap<MachineName, u64>>,
    /// The session whose initial directory arrived.
    synced: Mutex<Option<u64>>,
    complete: Mutex<Option<u64>>,
}

/// What is afoot on this machine: the latest, and the session that takes it
/// with what it was told, none yet when it has been told nothing.
#[derive(Default)]
struct Here {
    latest: Option<Arc<Afoot>>,
    taking: Option<(u64, Option<Arc<Afoot>>)>,
    sending: Option<u64>,
    rejected: crate::afoot::isolation::Problems,
}

/// What is afoot on another machine as the hub told this one: what there
/// works for an account logged in here, and, when this computer owns that
/// machine, how many agents are at work or waiting there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Elsewhere {
    pub seen: AfootSeen,
    pub busy: Option<u32>,
}

impl super::Link {
    /// Local notifications over the status feed already kept for this link.
    /// A missing id requests just the changed computer's snapshot.
    pub fn activity_changes(
        &self,
    ) -> tokio::sync::broadcast::Receiver<(MachineName, Option<fastctx_types::ResidentId>)> {
        self.inner.afoots.changes.get_or_init(|| tokio::sync::broadcast::channel(512).0).subscribe()
    }

    pub fn activity_on(&self, machine: &MachineName) -> Vec<ResidentNow> {
        let Some(generation) = self.inner.connection().map(|v| v.generation) else { return Vec::new() };
        let elsewhere = self.inner.afoots.elsewhere.lock();
        if self.inner.afoots.told.lock().get(machine) != Some(&generation) {
            return Vec::new();
        }
        elsewhere.get(machine).map(|a| a.seen.residents.values().cloned().collect()).unwrap_or_default()
    }

    /// Look up one changed resident without cloning every machine's jobs.
    pub fn activity_of(&self, address: &fastctx_types::Address) -> Option<ResidentNow> {
        let generation = self.inner.connection()?.generation;
        let elsewhere = self.inner.afoots.elsewhere.lock();
        if self.inner.afoots.told.lock().get(&address.machine) != Some(&generation) {
            return None;
        }
        elsewhere.get(&address.machine)?.seen.residents.get(&address.resident).cloned()
    }
}

impl Inner {
    /// What is afoot on this machine is `afoot` now: told to the hub as the
    /// session there takes it.
    pub(crate) fn tell_afoot(&self, mut afoot: Afoot) {
        crate::afoot::bounded::state(&mut afoot);
        let mut here = self.afoots.here.lock();
        let rejected = crate::afoot::isolation::state(&mut afoot, here.latest.as_deref());
        crate::afoot::isolation::report(&mut here.rejected, rejected, |reason| self.node.log(reason));
        let afoot = Arc::new(afoot);
        if here.latest.as_ref() == Some(&afoot) {
            return;
        }
        here.latest = Some(afoot);
        self.send_afoot(&mut here);
    }

    /// The session's directory arrived, allowing local status to be sent.
    /// A newer hub acknowledges its initial status snapshot separately.
    pub(super) fn afoot_synced(&self, generation: u64) {
        if self.view().afoot {
            let mut here = self.afoots.here.lock();
            here.taking = Some((generation, None));
            self.send_afoot(&mut here);
        }
        *self.afoots.synced.lock() = Some(generation);
        self.node.afoot_changed();
    }

    pub(super) fn afoot_started(&self, generation: u64, pending: bool) {
        *self.afoots.complete.lock() = (!pending).then_some(generation);
    }

    /// Called on the lines' thread as a pong says so: the node hears of it
    /// on its own runtime.
    pub(super) fn afoot_complete(&self, generation: u64) {
        *self.afoots.complete.lock() = Some(generation);
        self.tell_node(|node| node.afoot_changed());
    }

    /// Whether what the hub told of the other machines is as the session
    /// on now first gave it, or there is no session: false between a
    /// session's start and its first telling.
    pub(crate) fn afoot_ready(&self) -> bool {
        let Some(connection) = self.connection() else { return true };
        *self.afoots.synced.lock() == Some(connection.generation)
            && *self.afoots.complete.lock() == Some(connection.generation)
    }

    fn send_afoot(&self, here: &mut Here) {
        let Some((generation, _)) = &here.taking else { return };
        let generation = *generation;
        if here.latest.is_none() || here.sending == Some(generation) {
            return;
        }
        let Some(inner) = self.this.upgrade() else { return };
        here.sending = Some(generation);
        fastctx_platform::task::spawn(async move {
            if let Err(reason) = inner.write_afoot(generation).await {
                let mut here = inner.afoots.here.lock();
                if here.sending == Some(generation) {
                    here.sending = None;
                }
                inner.node.log(format!("publishing status: {reason}"));
            }
        });
    }

    async fn write_afoot(&self, generation: u64) -> Result<(), String> {
        loop {
            let (before, after) = {
                let mut here = self.afoots.here.lock();
                let Some((taking, before)) = &here.taking else { return Ok(()) };
                if *taking != generation {
                    return Ok(());
                }
                let Some(after) = &here.latest else {
                    here.sending = None;
                    return Ok(());
                };
                if before.as_ref() == Some(after) {
                    here.sending = None;
                    return Ok(());
                }
                (before.clone(), after.clone())
            };
            let connection = self
                .connection()
                .filter(|connection| connection.generation == generation)
                .ok_or_else(|| "the status connection ended".to_string())?;
            for frame in crate::afoot::Frames::new(before, after.clone()) {
                connection.up.write(Up::Afoot { change: Box::new(frame?) }).await?;
            }
            let mut here = self.afoots.here.lock();
            if here.taking.as_ref().is_none_or(|(taking, _)| *taking != generation) {
                return Ok(());
            }
            here.taking = Some((generation, Some(after.clone())));
            if here.latest.as_ref() == Some(&after) {
                here.sending = None;
                return Ok(());
            }
        }
    }

    /// The hub told, on the connection `generation`, how what is afoot on
    /// `machine` changed.
    pub(super) fn heard_afoot(
        &self,
        generation: u64,
        machine: MachineName,
        busy: Option<u32>,
        change: AfootChange<ResidentNow, RunningJob>,
    ) {
        {
            // The connection that told it is taken with what it told, under
            // the same lock: none reads the one without the other.
            let mut elsewhere = self.afoots.elsewhere.lock();
            let afoot = elsewhere.entry(machine.clone()).or_default();
            if let Some(signals) = self.afoots.changes.get().filter(|s| s.receiver_count() > 0) {
                if change.anew || change.residents.len() + change.residents_gone.len() > 128 {
                    let _ = signals.send((machine.clone(), None));
                } else {
                    let changed = change
                        .residents
                        .iter()
                        .filter(|row| {
                            let Some(old) = afoot.seen.residents.get(&row.about.id) else { return true };
                            old.entered_at != row.entered_at
                                || old.town != row.town
                                || old.removed != row.removed
                                || old.stopped != row.stopped
                                || old.sealed != row.sealed
                                || old.benched != row.benched
                                || old.moved != row.moved
                                || match (&old.now, &row.now) {
                                    (Some(old), Some(new)) => {
                                        old.latest_input != new.latest_input
                                            || old.last_turn != new.last_turn
                                            || old.turn != new.turn
                                    }
                                    (None, None) => false,
                                    _ => true,
                                }
                        })
                        .map(|r| &r.about.id);
                    for id in changed.chain(&change.residents_gone) {
                        let _ = signals.send((machine.clone(), Some(id.clone())));
                    }
                }
            }
            afoot.seen.apply(change);
            afoot.busy = busy;
            self.afoots.told.lock().insert(machine, generation);
        }
        self.node.afoot_changed();
    }

    /// A computer can return with identical conversations. In that case
    /// presence is the only new information the hub needs to send.
    pub(super) fn activity_route(&self, machine: &MachineName) {
        if let Some(signals) = self.afoots.changes.get().filter(|s| s.receiver_count() > 0) {
            let _ = signals.send((machine.clone(), None));
        }
    }

    /// Forget departed machines. Reconcile reachability here as well as in
    /// the incremental presence handler, using the view we actually replaced.
    pub(super) fn prune_afoot(&self, previous: &crate::directory::View, view: &crate::directory::View) {
        let machines: BTreeMap<_, _> = view.machines().map(|m| (&m.name, m.online)).collect();
        self.afoots.told.lock().retain(|machine, _| machines.contains_key(machine));
        let departed = {
            let mut elsewhere = self.afoots.elsewhere.lock();
            let mut gone = Vec::new();
            elsewhere.retain(|machine, _| {
                let keep = machines.contains_key(machine);
                if !keep {
                    gone.push(machine.clone());
                }
                keep
            });
            gone
        };
        if !departed.is_empty() {
            self.node.afoot_changed();
        }
        if self.afoots.changes.get().is_some_and(|s| s.receiver_count() > 0) {
            let mut before: BTreeMap<_, _> = previous.machines().map(|m| (&m.name, m.online)).collect();
            for (name, online) in machines {
                if before.remove(name) != Some(online) {
                    self.activity_route(name);
                }
            }
            for name in departed {
                self.activity_route(&name);
            }
        }
    }

    pub(crate) fn afoot_elsewhere(&self) -> BTreeMap<MachineName, Elsewhere> {
        self.afoots.elsewhere.lock().clone()
    }

    /// What the hub told of the machines it told of on the connection up
    /// now; none while none is.
    pub(crate) fn afoot_told_now(&self) -> BTreeMap<MachineName, Elsewhere> {
        let Some(connection) = self.connection() else { return BTreeMap::new() };
        let elsewhere = self.afoots.elsewhere.lock();
        let told = self.afoots.told.lock();
        elsewhere
            .iter()
            .filter(|(machine, _)| told.get(*machine) == Some(&connection.generation))
            .map(|(machine, afoot)| (machine.clone(), afoot.clone()))
            .collect()
    }
}
