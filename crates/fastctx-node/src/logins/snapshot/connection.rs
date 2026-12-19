//! A committed setting is immediately visible even while a complete login
//! inventory is waiting on unrelated host programs.

use fastctx_hosts::inventory::walk;
use fastctx_types::{agents::Integration, logins::MachineLogins};
use std::path::Path;

pub(super) fn apply(value: &mut MachineLogins, agent: &str, dir: &Path, into: bool, workbench: Option<bool>) {
    let Some(side) = value.of_mut(agent) else { return };
    let key = walk::key(dir);
    let take = |rows: &mut Vec<fastctx_types::logins::Login>| {
        rows.iter().position(|login| walk::key(&login.dir) == key).map(|i| (i, rows.remove(i)))
    };
    let (at, mut login) = if let Some((index, login)) = take(&mut side.listed) {
        (into.then_some(index), login)
    } else if let Some((index, login)) = take(&mut side.candidates) {
        ((!into).then_some(index), login)
    } else {
        return;
    };
    login.integration = if into { Integration::In } else { Integration::Out };
    login.drift = None;
    login.refresh_pending = None;
    login.workbench = into && workbench.unwrap_or(login.workbench);
    if !login.workbench {
        login.ledger = None;
        login.mine = None;
        login.limits = fastctx_types::agents::Fact::unavailable("only the workbench reads limits");
    }
    if !into {
        login.unattended = None;
        login.models.clear();
        login.pauses.clear();
    }
    let rows = if into { &mut side.listed } else { &mut side.candidates };
    rows.insert(at.unwrap_or(rows.len()), login);
}
