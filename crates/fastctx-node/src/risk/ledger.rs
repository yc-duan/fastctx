//! The pauses' ledger: each subject's pause on each login, and each asking
//! a holder made, as rows of the node's records under `@node`. Read and
//! written a row at a time; each write waits for the disk.

use super::{Pause, key};
use crate::records;
use fastctx_storage::Priority;
use fastctx_types::layout::{ConversationDir, WorldDir};
use fastctx_types::logins::LoginId;
use fastctx_types::risk::Subject;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;

const PAUSES: &str = "risk-pauses";
const OPS: &str = "risk-ops";

/// An asking a holder made, as it was asked: the same name asked again with
/// the same is done once; with something else, it is refused.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Op {
    pub(super) login: LoginId,
    pub(super) subject: Subject,
    pub(super) pause: bool,
    pub(super) version: Option<u64>,
}

fn scope(world: &WorldDir) -> ConversationDir {
    ConversationDir::at(&world.conversations().join("@node"))
}

/// Every pause the ledger holds, by its key.
pub(super) fn pauses(world: &WorldDir) -> io::Result<BTreeMap<String, Pause>> {
    let kept: Vec<Pause> = records::read(&scope(world), |rows| rows.all(PAUSES))?;
    Ok(kept.into_iter().map(|pause| (key(&pause.login, &pause.state.subject), pause)).collect())
}

/// The asking `name`, where it was made.
pub(super) fn op(world: &WorldDir, name: &str) -> io::Result<Option<Op>> {
    let name = name.to_string();
    records::read(&scope(world), move |rows| rows.get(OPS, &name))
}

/// Keeps `pause`, and with it the asking that made it, in one write.
pub(super) fn write(world: &WorldDir, pause: &Pause, asked: Option<(&str, &Op)>) -> io::Result<()> {
    let (pause, asked) = (pause.clone(), asked.map(|(name, op)| (name.to_string(), op.clone())));
    records::write_at(&scope(world), Priority::Interactive, 4096, move |rows| {
        rows.put(PAUSES, &key(&pause.login, &pause.state.subject), &pause)?;
        if let Some((name, op)) = &asked {
            rows.put(OPS, name, op)?;
        }
        Ok(())
    })
}

/// Keeps an asking that changed nothing.
pub(super) fn done(world: &WorldDir, name: &str, op: &Op) -> io::Result<()> {
    let (name, op) = (name.to_string(), op.clone());
    records::write_at(&scope(world), Priority::Interactive, 1024, move |rows| rows.put(OPS, &name, &op))
}
