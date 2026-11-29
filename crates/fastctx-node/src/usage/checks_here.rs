//! Each Claude Code login's comparisons on this machine, for the node's
//! checks (`crate::checks`): its week as reckoned against the vendor's
//! readings, and what its record told against its usage read whole.

use crate::Node;
use fastctx_types::checks::{LOGINS, LoginChecks};
use std::collections::HashMap;

/// The logins whose ledger counted any comparison, by their folders.
pub(crate) fn logins(node: &Node) -> Vec<LoginChecks> {
    let Ok(ledgers) = fastctx_platform::disk::read_dir(super::root(node)) else { return Vec::new() };
    let folders: HashMap<String, String> = crate::logins::claude_directories(node)
        .unwrap_or_default()
        .into_iter()
        .map(|dir| (format!("claude-{}", crate::homes::key(&dir)), crate::world::native(&dir)))
        .collect();
    let mut logins: Vec<LoginChecks> = ledgers
        .flatten()
        .filter_map(|ledger| {
            let name = ledger.file_name().to_string_lossy().into_owned();
            if !name.starts_with("claude-") {
                return None;
            }
            let path = ledger.path();
            let vendor = super::checks::told(&path);
            let (fable, shares) = super::told_checks::told(&path).unzip();
            (vendor.is_some() || fable.is_some()).then(|| LoginChecks {
                login: folders.get(&name).cloned().unwrap_or(name),
                vendor,
                fable,
                shares,
            })
        })
        .collect();
    logins.sort_by(|a, b| a.login.cmp(&b.login));
    logins.truncate(LOGINS);
    logins
}
