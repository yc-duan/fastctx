//! An Antigravity login's limits, read when the user asks with its own
//! usage command (`agy usage --json`, Antigravity 1.5.22 and later) on the
//! machine it is on, and kept with when they were read. Nothing is read
//! while no one looks, and no session is started to read them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastctx_types::agents::{AgentLimits, Fact};
use fastctx_types::ipc::Failure;
use jiff::Timestamp;

use crate::Node;

/// One change of the table at a time: two logins written at once both stay.
static WRITING: fastctx_platform::sync::Mutex<()> = fastctx_platform::sync::Mutex::new(());

/// Where the last reading of each login is kept, in the World.
const FILE: &str = "antigravity-limits.json";

/// Reads the limits of the login `dir` now, and keeps them.
pub(crate) async fn read(node: &Arc<Node>, dir: &Path) -> Result<AgentLimits, Failure> {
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
    .await?;
    let (keeping, home, kept) = (node.clone(), dir.to_path_buf(), limits.clone());
    fastctx_platform::task::blocking(move || keep(&keeping, &home, kept)).await?;
    Ok(limits)
}

/// The limits last read of the login `dir`.
pub(crate) fn kept(node: &Node, dir: &Path) -> Fact<AgentLimits> {
    match all(node).into_iter().find(|(known, _)| crate::homes::same_dir(known, dir)) {
        Some((_, limits)) => Fact::known(limits),
        None => Fact::unavailable("not read yet: they are read when asked for"),
    }
}

fn all(node: &Node) -> Vec<(PathBuf, AgentLimits)> {
    let path = node.world.path().join(FILE);
    fastctx_platform::disk::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BTreeMap<PathBuf, AgentLimits>>(&bytes).ok())
        .map(|kept| kept.into_iter().collect())
        .unwrap_or_default()
}

fn keep(node: &Node, dir: &Path, limits: AgentLimits) -> Result<(), Failure> {
    let _writing = WRITING.lock();
    let mut kept: BTreeMap<PathBuf, AgentLimits> =
        all(node).into_iter().filter(|(known, _)| !crate::homes::same_dir(known, dir)).collect();
    kept.insert(dir.to_path_buf(), limits);
    let bytes = serde_json::to_vec_pretty(&kept).expect("limits serialize");
    fastctx_platform::atomic::publish(&node.world.path().join(FILE), &bytes, fastctx_platform::Permissions::Private)
        .map_err(|error| Failure::new(format!("keeping Antigravity's limits: {error}")))
}
