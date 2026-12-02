//! The pauses' ledger: each subject's pause on each login, paused or let
//! go, and each asking a holder made, as rows of the node's records under
//! `@node`. Read and written a row at a time; each write waits for the disk.

use super::{Asking, Pause, key};
use crate::records;
use fastctx_storage::Priority;
use fastctx_types::layout::{ConversationDir, WorldDir};
use std::collections::BTreeMap;
use std::io;

const PAUSES: &str = "risk-pauses";
const ASKINGS: &str = "risk-askings";

fn scope(world: &WorldDir) -> ConversationDir {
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

/// The asking `name`, where it was made.
pub(super) fn asked(world: &WorldDir, name: &str) -> io::Result<Option<Asking>> {
    let name = name.to_string();
    records::read(&scope(world), move |rows| rows.get(ASKINGS, &name))
}

/// Keeps `pause`, and with it the asking that made it stand so, in one
/// write.
pub(super) fn write(world: &WorldDir, pause: &Pause) -> io::Result<()> {
    let pause = pause.clone();
    records::write_at(&scope(world), Priority::Interactive, 4096, move |rows| {
        rows.put(PAUSES, &key(&pause.login, &pause.state.subject), &pause)?;
        if let Some(asked) = &pause.asked {
            rows.put(ASKINGS, &asked.name, asked)?;
        }
        Ok(())
    })
}

/// Keeps an asking that changed nothing.
pub(super) fn asked_done(world: &WorldDir, asking: &Asking) -> io::Result<()> {
    let asking = asking.clone();
    records::write_at(&scope(world), Priority::Interactive, 1024, move |rows| rows.put(ASKINGS, &asking.name, &asking))
}
