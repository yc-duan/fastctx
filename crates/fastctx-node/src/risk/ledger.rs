//! The pauses' ledger: each subject's pause on each login, paused or let
//! go, and each asking made, as rows of the node's records under `@node`.
//! Read and written a row at a time; each write waits for the disk.

use super::{Asking, Pause, Seal, key};
use crate::records;
use fastctx_storage::Priority;
use fastctx_types::layout::{ConversationDir, WorldDir};
use std::collections::BTreeMap;
use std::io;

const PAUSES: &str = "risk-pauses";
const ASKINGS: &str = "risk-askings";
/// Each conversation sealed here, by its id: kept once its conversation is
/// gone too.
const SEALS: &str = "risk-seals";

pub(super) fn scope(world: &WorldDir) -> ConversationDir {
    ConversationDir::at(&world.conversations().join("@node"))
}

/// Every pause the ledger holds, by its key.
pub(super) fn pauses(world: &WorldDir) -> io::Result<BTreeMap<String, Pause>> {
    let kept: Vec<Pause> = records::read(&scope(world), |rows| rows.all(PAUSES))?;
    Ok(kept.into_iter().map(|pause| (key(&pause.login, &pause.state.subject), pause)).collect())
}

/// The pause kept under `key`, paused or let go.
pub(super) fn pause(world: &WorldDir, key: &str) -> io::Result<Option<Pause>> {
    let key = key.to_string();
    records::read(&scope(world), move |rows| rows.get(PAUSES, &key))
}

/// The asking `name`, where it was made, and the pause kept under `key`,
/// read as one.
pub(super) fn both(world: &WorldDir, name: &str, key: &str) -> io::Result<(Option<Asking>, Option<Pause>)> {
    let (name, key) = (name.to_string(), key.to_string());
    records::read(&scope(world), move |rows| Ok((rows.get(ASKINGS, &name)?, rows.get(PAUSES, &key)?)))
}

/// Returns once every write asked of the ledger before is done.
pub(super) fn barrier(world: &WorldDir) -> io::Result<()> {
    records::write_at(&scope(world), Priority::Interactive, 0, |_| Ok(()))
}

/// Keeps `pause`, and with it the asking that made it stand so, in one
/// write: an asking of that name kept already, with something else, stays
/// as it was.
pub(super) fn write(world: &WorldDir, pause: &Pause) -> io::Result<()> {
    let pause = pause.clone();
    records::write_at(&scope(world), Priority::Interactive, 4096, move |rows| {
        rows.put(PAUSES, &key(&pause.login, &pause.state.subject), &pause)?;
        if let Some(asked) = &pause.asked
            && rows.get::<Asking>(ASKINGS, &asked.name)?.is_none()
        {
            rows.put(ASKINGS, &asked.name, asked)?;
        }
        Ok(())
    })
}

/// Every conversation sealed here, its archive made or not.
pub(super) fn seals(world: &WorldDir) -> io::Result<Vec<Seal>> {
    records::read(&scope(world), |rows| rows.all(SEALS))
}

/// Keeps `seal`: the event and time of one kept already stay, and an
/// archive kept as made stays made.
pub(super) fn seal(world: &WorldDir, seal: &Seal) -> io::Result<()> {
    let seal = seal.clone();
    records::write_at(&scope(world), Priority::Interactive, 1024, move |rows| {
        let key = seal.resident.as_str().to_string();
        let kept = match rows.get::<Seal>(SEALS, &key)? {
            Some(kept) => Seal { archived: kept.archived || seal.archived, ..kept },
            None => seal,
        };
        rows.put(SEALS, &key, &kept)
    })
}

/// Keeps an asking that changed nothing.
pub(super) fn asked_done(world: &WorldDir, asking: &Asking) -> io::Result<()> {
    let asking = asking.clone();
    records::write_at(&scope(world), Priority::Interactive, 1024, move |rows| {
        if rows.get::<Asking>(ASKINGS, &asking.name)?.is_none() {
            rows.put(ASKINGS, &asking.name, &asking)?;
        }
        Ok(())
    })
}
