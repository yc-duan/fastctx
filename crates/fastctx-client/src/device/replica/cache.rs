//! Device storage uses the same local release rules as a desktop.
use super::{HubId, Link, Replica};
use crate::{history_cache, history_storage::Selection, timeline_copy::read_by};
use fastctx_content::v2::{HeldScope, Library};
use fastctx_types::{
    AccountName,
    data::{Cleared, CopyHeld},
};
use std::{collections::BTreeSet, sync::Arc};

fn readable(link: &Link, account: &AccountName, scope: &HeldScope) -> bool {
    let view = link.view();
    fastctx_types::assets::of_conversation(&scope.key)
        && scope.hub.as_deref() == Some(view.hub.as_str())
        && view.logged_in(&view.me, account)
        && read_by(&view.directory, scope, std::slice::from_ref(account), Some(account))
}

fn paused(library: &Library, selection: &Selection, link: &Link, scope: &HeldScope) -> bool {
    let view = link.view();
    let Some(me) = view.me() else { return false };
    view.storage
        && !me.logins.iter().any(|account| {
            let Some(user) = view.account(account) else { return false };
            readable(link, account, scope)
                && selection
                    .follows(library, &scope.key, account.as_str(), user.opened.as_millisecond())
                    .unwrap_or_default()
        })
}

impl Replica {
    pub(super) async fn expire(&self, link: &Arc<Link>) -> Result<(), String> {
        let (library, link, device) = (self.library.clone(), link.clone(), self.device());
        let previews = self.previews.clone();
        fastctx_platform::task::blocking(move || {
            let view = link.view();
            let Some(me) = view.me().filter(|_| view.storage && link.view_current()) else { return Ok(()) };
            let selection = Selection::read(&library, &link)?;
            for account in &me.logins {
                let Some(person) = view.account(account).filter(|a| !a.locked) else { continue };
                let Some(pref) = selection.preference(account.as_str(), person.opened.as_millisecond()) else {
                    continue;
                };
                if pref.policy.cache_days.is_none() && pref.policy.cache_mib.is_none() {
                    continue;
                }
                let held = library.held_scopes().map_err(|e| e.to_string())?;
                let eligible =
                    held.iter().filter(|s| readable(&link, account, s) && paused(&library, &selection, &link, s));
                let targets = history_cache::expired(&library, &pref.policy, eligible, &device)?;
                if !targets.is_empty() {
                    let scopes = held.iter().filter(|s| targets.contains(&(s.key.clone(), s.holding)));
                    let result = history_cache::clear(&library, scopes, device, true, |s| {
                        readable(&link, account, s) && paused(&library, &selection, &link, s)
                    })?;
                    if result.scopes > 0
                        && let Some(cache) = previews.upgrade()
                    {
                        let released: BTreeSet<_> =
                            result.keys.into_iter().map(|copy| (copy.scope, copy.holding)).collect();
                        cache
                            .withdraw_last_pages(link.hub(), |page| {
                                !released.contains(&(page.scope.clone(), page.holding))
                            })
                            .map_err(|e| e.to_string())?;
                    }
                    if let Some(error) = result.failed {
                        return Err(error);
                    }
                }
            }
            Ok(())
        })
        .await
    }

    pub(crate) async fn clear_history(
        &self,
        hub: &HubId,
        account: AccountName,
        only: Option<Vec<CopyHeld>>,
        apply: bool,
    ) -> Result<Cleared, String> {
        let (library, link, device) = (self.library.clone(), self.link(hub)?, self.device());
        let previews = self.previews.clone();
        let cleared = fastctx_platform::task::blocking(move || {
            let view = link.view();
            if !view.logged_in(&view.me, &account) {
                return Err("sign in to this account to clear its history cache".into());
            }
            let selection = Selection::read(&library, &link)?;
            let held = library.held_scopes().map_err(|e| e.to_string())?;
            let only = only.map(|list| list.into_iter().map(|s| (s.scope, s.holding)).collect::<BTreeSet<_>>());
            let eligible = held.iter().filter(|s| {
                only.as_ref().is_none_or(|choices| choices.contains(&(s.key.clone(), s.holding)))
                    && readable(&link, &account, s)
                    && paused(&library, &selection, &link, s)
            });
            let result = history_cache::clear(&library, eligible, device, apply, |s| {
                readable(&link, &account, s) && paused(&library, &selection, &link, s)
            })?;
            if apply && let Some(cache) = previews.upgrade() {
                cache
                    .withdraw_last_pages(link.hub(), |saved| {
                        saved.account != account
                            || only.as_ref().is_some_and(|list| !list.contains(&(saved.scope.clone(), saved.holding)))
                    })
                    .map_err(|error| error.to_string())?;
            }
            Ok::<_, String>(result)
        })
        .await?;
        if apply && cleared.scopes > 0 {
            self.call_whole(hub);
        }
        Ok(cleared)
    }
}
