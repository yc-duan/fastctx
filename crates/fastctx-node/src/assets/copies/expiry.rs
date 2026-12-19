//! Apply account limits to old histories in the normal upkeep pass.
//! A cache policy can select candidates, never authorize their removal.

use super::*;
use fastctx_client::history_cache;

pub(crate) fn expire(node: &Arc<Node>) -> Result<(), String> {
    let Some(assets) = &node.assets else { return Ok(()) };
    let mut held = None;
    for link in node.links() {
        let view = link.view();
        let Some(me) = view.me().filter(|_| link.view_current()) else { continue };
        let hub = view.hub.as_str();
        let Some(selected) = assets.copies.selected(hub).filter(|s| s.require_complete().is_ok()) else { continue };
        for account in &me.logins {
            let Some(person) = view.account(account).filter(|a| !a.locked) else { continue };
            let opened = person.opened.as_millisecond();
            let name = account.as_str();
            let Some(pref) = selected.preference(name, opened) else { continue };
            // Keep a manually selected copy until the account revision
            // that carries the earlier choice is visible.
            if !pref.policy.devices.contains_key(&selected.device)
                && assets.copies.earlier(&link, account).is_some_and(|old| old.state == State::On)
            {
                continue;
            }
            if pref.policy.cache_days.is_none() && pref.policy.cache_mib.is_none() {
                continue;
            }
            if held.is_none() {
                held = Some(assets.library.held_scopes().map_err(|e| e.to_string())?)
            }
            let paused = assets.copies.paused_now();
            let copies = held.iter().flatten().filter(|scope| {
                scope.hub.as_deref() == Some(hub) && paused.contains(&scope.key) && read_by(scope, name, opened)
            });
            let expired = history_cache::expired(&assets.library, &pref.policy, copies, &assets.device())?;
            if !expired.is_empty() {
                let still = || {
                    let same = assets
                        .copies
                        .selected(hub)
                        .is_some_and(|s| s.preference(name, opened).is_some_and(|p| p.version == pref.version));
                    if same { Ok(()) } else { Err("the cache policy changed".into()) }
                };
                if let Some(error) = clear(node, hub, name, true, Some(&expired), Some(&still))?.failed {
                    return Err(error);
                }
            }
        }
    }
    Ok(())
}
