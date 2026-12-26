//! A workbench may be used off the account's computers. This never makes
//! it a replica or a publisher of the account's private records.

use super::runner;
use crate::{
    directory::{Directory, Member},
    storage,
};
use fastctx_types::{AccountName, memories::Runner};

pub const UNAVAILABLE: &str = "the selected workbench login or its permission is no longer available";

/// Recheck the exact grant, not just the right to use some login there.
/// The destination additionally resolves default and explicit directories
/// against the login currently installed on that machine.
pub fn execution<'a>(dir: &'a Directory, account: &AccountName, choice: &Runner) -> Option<&'a Member> {
    let Some(via) = &choice.via else { return runner(dir, account, &choice.device) };
    let target = dir
        .member(&choice.machine)
        .filter(|m| storage::id(m) == choice.device)
        .or_else(|| dir.machines().find(|m| storage::id(m) == choice.device))?;
    if target.managed || !target.is_machine() || target.home.as_ref() != Some(&via.owner) {
        return None;
    }
    let rights = dir.rights(account, &target.name);
    let allowed = match &via.grant {
        None => rights.hands && rights.agents,
        Some(grant) => {
            choice.host.codex()
                && !rights.hands
                && rights.agents
                && dir.assisting(account, &target.name).any(|a| {
                    a.agent.as_str() == choice.host.name()
                        && a.grants().any(|id| id == grant)
                        && choice.matches(a.home.as_deref(), via.default_login)
                })
        }
    };
    allowed.then_some(target)
}
