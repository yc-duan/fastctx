//! Take explicit preferences from a previous installation into the
//! account. An inferred choice based on foreground activity never moves.

use super::{Copies, Entry, Source, State, pinned};
use crate::Node;
use fastctx_net::{link::Link, storage};
use fastctx_types::{
    AccountName,
    storage::{Answer, History, Request, View},
};
use std::sync::Arc;

fn mode(entry: &Entry) -> History {
    match entry.state {
        State::On => History::All,
        State::Paused => History::OnDemand,
    }
}

impl Copies {
    /// Until the hub has the setting, include it in the first editor
    /// too. Saving a file destination must not clear this computer's choice.
    pub(crate) fn include_earlier(&self, link: &Link, page: &mut View) {
        let view = link.view();
        let Some(me) = page.devices.iter().find(|d| d.here) else { return };
        let Some(who) = view.account(&page.account) else { return };
        let kept = self.kept.lock();
        if let Some(entry) = pinned(&kept, page.network.as_str(), page.account.as_str(), who.opened.as_millisecond()) {
            page.policy.devices.entry(me.id.clone()).or_insert_with(|| mode(entry));
        }
    }

    pub(crate) fn earlier(&self, link: &Link, account: &AccountName) -> Option<Entry> {
        let view = link.view();
        let who = view.account(account)?;
        if !view.storage || !view.me().is_some_and(|me| storage::owned(me, account)) {
            return None;
        }
        pinned(&self.kept.lock(), view.hub.as_str(), account.as_str(), who.opened.as_millisecond()).cloned()
    }

    pub(crate) fn retire(&self, entry: &Entry) -> Result<(), String> {
        let mut kept = self.kept.lock();
        let mut next = kept.clone();
        next.accounts.retain(|e| e != entry);
        if next.accounts.len() != kept.accounts.len() {
            self.write(&next).map_err(|e| e.to_string())?;
            *kept = next;
        }
        Ok(())
    }
}

/// The normal per-hub pass retries a conflict by reading the new revision.
/// No registry or local mutex is held while asking the hub.
pub(in crate::assets) async fn adopt(node: &Arc<Node>, link: &Link) {
    let Some(assets) = &node.assets else { return };
    let view = link.view();
    if !view.storage || !link.view_current() {
        return;
    }
    let Some(me) = view.me() else { return };
    let pending: Vec<_> = assets
        .copies
        .kept
        .lock()
        .accounts
        .iter()
        .filter(|e| e.hub == view.hub.as_str() && e.source == Source::Owner)
        .cloned()
        .collect();
    for entry in pending {
        let Ok(account) = AccountName::try_from(entry.account.clone()) else { continue };
        if !storage::owned(me, &account)
            || !view.account(&account).is_some_and(|a| !a.locked && a.opened.as_millisecond() == entry.opened)
        {
            continue;
        }
        if entry.recent
            && assets.copies.selected(&entry.hub).is_none_or(|s| s.preference(&entry.account, entry.opened).is_none())
        {
            continue;
        }
        if let Err(error) = transfer(node, link, account, entry).await {
            node.log.line(format_args!("carrying over a history setting: {error}"));
        }
    }
}

async fn transfer(node: &Arc<Node>, link: &Link, account: AccountName, entry: Entry) -> Result<(), String> {
    let Answer::Settings { view } = storage::answer(link, &account, Request::Settings).await? else {
        return Err("expected storage settings".into());
    };
    let Some(here) = view.devices.iter().find(|d| d.here) else { return Ok(()) };
    let mut policy = view.policy;
    if !policy.devices.contains_key(&here.id) {
        let known = |key: &String| view.devices.iter().any(|d| &d.id == key);
        policy.devices.retain(|key, _| known(key));
        policy.pinned.retain(|key, _| known(key));
        let active = link.view();
        if active.account(&account).is_none_or(|a| a.opened.as_millisecond() != entry.opened)
            || !node.assets.as_ref().is_some_and(|a| a.copies.kept.lock().accounts.contains(&entry))
        {
            return Ok(());
        }
        policy.devices.insert(here.id.clone(), mode(&entry));
        let request = Request::Save { expected: view.version, policy };
        storage::answer(link, &account, request).await?;
    }
    let writing = node.clone();
    fastctx_platform::task::blocking(move || {
        if let Some(assets) = &writing.assets {
            assets.copies.retire(&entry)?;
        }
        Ok(())
    })
    .await
}
