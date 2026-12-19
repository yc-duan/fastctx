//! An Antigravity login's limits, read when the user asks with its own
//! usage command (`agy usage --json`, Antigravity 1.5.22 and later) on the
//! machine it is on, and kept with when they were read. Nothing is read
//! while no one looks, and no session is started to read them.

use fastctx_hosts::inventory::walk;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use fastctx_types::agents::{AgentLimits, Fact};
use fastctx_types::ipc::Failure;
use jiff::Timestamp;

use crate::Node;

/// The CLI reports windows, not an account identifier. A directory is not
/// proof of identity across restarts or a change to a shared system login.
#[derive(Default)]
pub(super) struct Readings {
    next: u64,
    latest: BTreeMap<String, (u64, Option<AgentLimits>)>,
}

pub(crate) fn invalidate(node: &Node) {
    let mut readings = node.antigravity.readings.lock();
    if !readings.latest.is_empty() {
        readings.latest.clear();
        drop(readings);
        crate::logins::changed(node);
    }
}

pub(crate) fn kept(node: &Node, dir: &Path) -> Fact<AgentLimits> {
    let key = walk::key(dir);
    match node.antigravity.readings.lock().latest.get(&key) {
        Some((_, Some(limits))) => Fact::known(limits.clone()),
        _ => Fact::unavailable("no reading for the current Antigravity sign-in"),
    }
}

pub(crate) async fn read(node: &Arc<Node>, dir: &Path) -> Result<AgentLimits, Failure> {
    let key = walk::key(dir);
    let ticket = {
        let mut readings = node.antigravity.readings.lock();
        readings.next = readings.next.wrapping_add(1);
        let ticket = readings.next;
        readings.latest.entry(key.clone()).or_default().0 = ticket;
        ticket
    };
    let (reading, home) = (node.clone(), dir.to_path_buf());
    let limits = fastctx_platform::task::blocking(move || {
        let (program, env, user_home) = super::launch::for_login(&reading, &home)?;
        let mut args: Vec<&str> = program.before.iter().map(String::as_str).collect();
        args.extend(["usage", "--json"]);
        let answer = fastctx_hosts::agents::output(&program.path, &args, &user_home, &env).map_err(Failure::new)?;
        if !answer.status.success() {
            let said = String::from_utf8_lossy(&answer.stderr).trim().chars().take(400).collect::<String>();
            return Err(Failure::new(format!("agy usage exited {}: {said}", answer.status)));
        }
        let now = Timestamp::now();
        let offset = jiff::tz::TimeZone::system().to_offset(now).seconds();
        fastctx_hosts::acp::antigravity::limits(&answer.stdout, now, i64::from(offset)).map_err(Failure::new)
    })
    .await;
    {
        let mut readings = node.antigravity.readings.lock();
        let Some((_, saved)) = readings.latest.get_mut(&key).filter(|(current, _)| *current == ticket) else {
            return Err(Failure::not_run("the Antigravity login or its reading changed during refresh"));
        };
        *saved = limits.as_ref().ok().cloned();
    }
    crate::logins::changed(node);
    limits
}
