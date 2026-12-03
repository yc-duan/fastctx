//! Bringing the ways that keep what is paused and sealed here to agree, at
//! start once the node's records can be read, and again later where the
//! ledger could not be read then: by subject and version for pauses; for
//! seals, one any way keeps is kept by every way, the ledger's event
//! standing where two ways name different ones, and an archive made only
//! where it was made of that event.

use super::{Risk, Seal, View, ledger, newer, sidecar, stops};
use crate::Node;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

impl Risk {
    /// Takes in what the ledger holds against what the sidecar did, subject
    /// by subject, by version: a letting go or a later pause the ledger kept
    /// stands, and a pause the sidecar kept that never reached the ledger is
    /// written to it with its asking; seals likewise (`settle_seals`). Called
    /// at start, once the node's records can be read and before any
    /// conversation is recovered; where the ledger could not be read then,
    /// again later (`settle_late`). The seals known by it alone.
    pub(crate) fn settle(
        &self,
        world: &fastctx_types::layout::WorldDir,
        log: &crate::log::Log,
        residents: &crate::residents::Residents,
        machine: &crate::machine::MachineFile,
    ) -> Vec<Seal> {
        let read = ledger::pauses(world)
            .and_then(|kept| Ok((kept, ledger::seals(world)?)))
            .and_then(|(kept, seals)| Ok((kept, seals, ledger::stopped(world)?)));
        let (kept, seals, stopped) = match read {
            Ok(read) => read,
            Err(error) => {
                log.line(format_args!("reading the pauses' ledger: {error}; what the sidecar holds stands"));
                return Vec::new();
            }
        };
        let view = self.view();
        let mut next = (*view).clone();
        let (mut whole, learned) = self.settle_seals(world, log, residents, &mut next, seals);
        // Work kept as stopping in either way stops; of the two ways, the one
        // whose stop was opened again more often stands, and of two opened
        // again as often, kept as done in either, it is done. The ledger is
        // written where the sidecar stood.
        let mut in_ledger = BTreeSet::new();
        for kept in stopped {
            let key = stops::key(&kept.address);
            let merged = match next.stopped.get(&key) {
                Some(here) => stops::Stopping::merged(&kept, here),
                None => kept.clone(),
            };
            // Written below where the sidecar held what the ledger did not.
            if merged == kept {
                in_ledger.insert(key.clone());
            }
            next.stopped.insert(key, merged);
        }
        for (key, stopping) in &next.stopped {
            if !in_ledger.contains(key)
                && let Err(error) = ledger::stopping(world, stopping)
            {
                whole = false;
                log.line(format_args!("keeping that {}'s work stops: {error}", stopping.address));
            }
        }
        // A colleague here whose work stops is stopped for good in memory and
        // in its own records, whichever of them lost it.
        for stopping in next.stopped.values() {
            let id = &stopping.address.resident;
            if !machine.is(&stopping.address.machine) || !residents.knows(id) || residents.sealed(id).is_some() {
                continue;
            }
            let how = fastctx_types::risk::Stopped { at: stopping.at, source: Some(stopping.source.clone()) };
            residents.mark_stopped(id, &how);
            let directory = world.conversation(id);
            let written = match crate::residents::read_stopped(&directory) {
                Ok(None) => crate::residents::write_stopped(&directory, &how),
                Ok(Some(_)) => Ok(()),
                Err(error) => Err(error),
            };
            if let Err(error) = written {
                whole = false;
                log.line(format_args!("keeping that {id}'s work stopped: {error}; it stands stopped"));
            }
        }
        let mut unwritten = Vec::new();
        let keys: BTreeSet<&String> = kept.keys().chain(view.pauses.keys()).collect();
        for key in keys {
            match (view.pauses.get(key), kept.get(key)) {
                (here, Some(kept)) if here.is_none_or(|here| newer(&kept.state, &here.state)) => {
                    if kept.state.paused {
                        next.pauses.insert(key.clone(), kept.clone());
                    } else {
                        next.pauses.remove(key);
                    }
                }
                (Some(here), kept) if kept.is_none_or(|kept| newer(&here.state, &kept.state)) => {
                    unwritten.push(here.clone());
                }
                _ => {}
            }
        }
        for pause in unwritten {
            if let Err(error) = ledger::write(world, &pause) {
                whole = false;
                log.line(format_args!("keeping a pause in the ledger: {error}; it stands as the sidecar holds it"));
            }
        }
        whole &= super::auto::settle(world, log, &mut next);
        if let Err(error) = sidecar::publish(world, &next) {
            whole = false;
            log.line(format_args!("keeping what is paused here: {error}"));
        }
        *self.view.lock() = Arc::new(next);
        self.settled.store(whole, Ordering::Release);
        learned
    }

    /// Takes in the seals the ledger keeps, those the sidecar did and those
    /// conversations' own records keep: one any way keeps is sealed in every
    /// way, of a conversation still here, and one of a conversation gone is
    /// let go of in memory and the sidecar. Where the ledger and the sidecar
    /// name different events, the ledger's stands, and an archive is made
    /// only where it was made of the event that stands. Whether every way
    /// was written, and the seals memory did not hold.
    fn settle_seals(
        &self,
        world: &fastctx_types::layout::WorldDir,
        log: &crate::log::Log,
        residents: &crate::residents::Residents,
        next: &mut View,
        seals: Vec<Seal>,
    ) -> (bool, Vec<Seal>) {
        let mut whole = true;
        let held: BTreeSet<String> = next.sealed.keys().cloned().collect();
        // Of a conversation gone, deleted once its archive was whole: the
        // ledger alone keeps it.
        next.sealed.retain(|_, seal| residents.knows(&seal.resident));
        let mut in_ledger: BTreeMap<String, Seal> = BTreeMap::new();
        for kept in seals {
            if !residents.knows(&kept.resident) {
                continue;
            }
            let key = kept.resident.as_str().to_string();
            let merged = match next.sealed.get(&key) {
                Some(here) => Seal::merged(&kept, here),
                None => kept.clone(),
            };
            next.sealed.insert(key.clone(), merged);
            in_ledger.insert(key, kept);
        }
        // Sealed by its own records alone, the other ways lost.
        for record in residents.everyone() {
            let key = record.about.id.as_str().to_string();
            if next.sealed.contains_key(&key) {
                continue;
            }
            if let Some(sealed) = &record.sealed
                && let Some(login) = &sealed.login
            {
                next.sealed.insert(
                    key,
                    Seal {
                        resident: record.about.id.clone(),
                        login: login.clone(),
                        event: sealed.event.clone(),
                        at: sealed.at,
                        archived: false,
                        remade: 0,
                        deleting: false,
                        acting: Some(record.about.acting.clone()),
                        name: None,
                    },
                );
            }
        }
        for (key, seal) in &next.sealed {
            residents.mark_sealed(&seal.resident, &seal.how());
            let directory = world.conversation(&seal.resident);
            let mut written = Ok(());
            if in_ledger.get(key) != Some(seal) {
                written = ledger::seal(world, seal);
            }
            if written.is_ok() {
                written = match crate::residents::read_sealed(&directory) {
                    Ok(None) => crate::residents::write_sealed(&directory, &seal.how()),
                    Ok(Some(_)) => Ok(()),
                    Err(error) => Err(error),
                };
            }
            if let Err(error) = written {
                whole = false;
                log.line(format_args!("keeping that {} is sealed: {error}; it stands sealed", seal.resident));
            }
        }
        let learned =
            next.sealed.iter().filter(|(key, _)| !held.contains(*key)).map(|(_, seal)| seal.clone()).collect();
        (whole, learned)
    }

    /// `settle`, where it could not be done whole at start: holding the
    /// change, and every hold published again after; every seal is followed
    /// again, as one known before may have been taken back by the ledger to
    /// an archive not whole or a stop not done, and work another machine told
    /// of that the ledger alone kept stops too.
    pub(crate) async fn settle_late(&self, node: &Arc<Node>) {
        if self.settled.load(Ordering::Acquire) {
            return;
        }
        let before = self.view();
        {
            let _changing = self.changing.lock().await;
            let (world, log, machine) = (node.world.clone(), node.log.clone(), node.machine_names());
            let risk = node.clone();
            fastctx_platform::task::blocking(move || risk.risk.settle(&world, &log, &risk.residents, &machine)).await;
        }
        // The ledger could not be read again: nothing was learned to follow.
        if Arc::ptr_eq(&before, &self.view()) {
            return;
        }
        self.changed.send_modify(|count| *count += 1);
        self.resume_seals(node).await;
    }
}
