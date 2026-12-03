//! The pauses' ledger: each subject's pause on each login, paused or let
//! go, and each asking made, as rows of the node's records under `@node`.
//! Read and written a row at a time; each write waits for the disk.

use super::auto::AutoSet;
use super::stops::{Outcome, Stopping};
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
pub(super) const SEALS: &str = "risk-seals";
/// Each conversation whose work stops for good, here or elsewhere, by its
/// address.
const STOPPED: &str = "risk-stopped";
/// What came of stopping each conversation's work, by its address.
const STOPS: &str = "risk-stops";
/// How a holder last set each login's automatic pausing, by the login.
const AUTO: &str = "risk-auto";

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

/// Every asking kept, every pause as it last stood and every conversation
/// sealed here, read as one: what a holder is told of a login's pauses is
/// put together from them (`told`).
pub(super) fn told(world: &WorldDir) -> io::Result<(Vec<Asking>, Vec<Pause>, Vec<Seal>)> {
    records::read(&scope(world), |rows| Ok((rows.all(ASKINGS)?, rows.all(PAUSES)?, rows.all(SEALS)?)))
}

/// Every conversation sealed here, its archive made or not.
pub(super) fn seals(world: &WorldDir) -> io::Result<Vec<Seal>> {
    records::read(&scope(world), |rows| rows.all(SEALS))
}

/// The seal of `resident` kept here, its archive made or not.
pub(super) fn seal_of(world: &WorldDir, resident: &fastctx_types::ResidentId) -> io::Result<Option<Seal>> {
    let key = resident.as_str().to_string();
    records::read(&scope(world), move |rows| rows.get(SEALS, &key))
}

/// Keeps `seal`, as `Seal::merged` has it with one kept already: the event
/// and time of that one stay, and of the same event, the keeping made again
/// more often stands.
pub(super) fn seal(world: &WorldDir, seal: &Seal) -> io::Result<()> {
    let seal = seal.clone();
    records::write_at(&scope(world), Priority::Interactive, 1024, move |rows| {
        let key = seal.resident.as_str().to_string();
        let kept = match rows.get::<Seal>(SEALS, &key)? {
            Some(kept) => Seal::merged(&kept, &seal),
            None => seal,
        };
        rows.put(SEALS, &key, &kept)
    })
}

/// Every conversation whose work stops for good, done or not.
pub(super) fn stopped(world: &WorldDir) -> io::Result<Vec<Stopping>> {
    records::read(&scope(world), |rows| rows.all(STOPPED))
}

/// Keeps `stopping`: one kept already keeps its source and time; of the
/// two, the one opened again more often stands, and of two opened again as
/// often, one kept as done stays done; for whom it worked, kept by either,
/// is kept.
pub(super) fn stopping(world: &WorldDir, stopping: &Stopping) -> io::Result<()> {
    let stopping = stopping.clone();
    records::write_at(&scope(world), Priority::Interactive, 1024, move |rows| {
        let key = super::stops::key(&stopping.address);
        let kept = match rows.get::<Stopping>(STOPPED, &key)? {
            Some(kept) => Stopping::merged(&kept, &stopping),
            None => stopping,
        };
        rows.put(STOPPED, &key, &kept)
    })
}

/// Keeps what came of stopping the work of `stopping`.
pub(super) fn stops(world: &WorldDir, stopping: &Stopping, outcomes: &[Outcome]) -> io::Result<()> {
    let (key, outcomes) = (super::stops::key(&stopping.address), outcomes.to_vec());
    let bytes = 512 * outcomes.len().max(1);
    records::write_at(&scope(world), Priority::Background, bytes, move |rows| rows.put(STOPS, &key, &outcomes))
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

/// How a holder last set each login's automatic pausing.
pub(super) fn auto(world: &WorldDir) -> io::Result<Vec<AutoSet>> {
    records::read(&scope(world), |rows| rows.all(AUTO))
}

/// Keeps `set` as how its login's automatic pausing was last set, the
/// spans it was off carried on from the one kept before: as it is kept.
pub(super) fn write_auto(world: &WorldDir, set: AutoSet) -> io::Result<AutoSet> {
    records::write_at(&scope(world), Priority::Interactive, 2048, move |rows| {
        let key = String::from(set.login.clone());
        let next = AutoSet::after(rows.get::<AutoSet>(AUTO, &key)?.as_ref(), set);
        rows.put(AUTO, &key, &next)?;
        Ok(next)
    })
}

/// How the automatic pausing of `login` was last set, read within a write.
pub(in crate::risk) fn auto_in(
    rows: &records::Rows<'_>,
    login: &fastctx_types::logins::LoginId,
) -> fastctx_storage::Result<Option<AutoSet>> {
    rows.get(AUTO, login.as_str())
}
