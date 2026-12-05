//! Management edits whose authority inputs and row identities stay unchanged.

use fastctx_net::wire::Change;
use fastctx_types::{AccountName, MachineName};

use crate::store::{BookEdit, Store};

#[cfg(feature = "change-drill")]
std::thread_local! {
    static FORCE_FULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(feature = "change-drill")]
pub(crate) fn forced_full<T>(work: impl FnOnce() -> T) -> T {
    FORCE_FULL.with(|force| {
        let before = force.replace(true);
        let result = work();
        force.set(before);
        result
    })
}

pub(crate) fn rows(store: &Store, account: &AccountName, change: &Change) -> BookEdit {
    #[cfg(feature = "change-drill")]
    if FORCE_FULL.with(std::cell::Cell::get) {
        return BookEdit::Full;
    }
    if !store.acting_clean {
        return BookEdit::Full;
    }
    let index = store.indexed();
    match change {
        Change::History { .. }
        | Change::Collab { .. }
        | Change::Profile { .. }
        | Change::MemorySettings { .. }
        | Change::Layer { .. }
        | Change::Subagents { .. } => {
            index.accounts_named(account).first().copied().map_or(BookEdit::Audit, BookEdit::Account)
        }
        Change::Group { machine, .. } => index
            .member(machine)
            .and_then(|member| index.key_position(&member.key))
            .map_or(BookEdit::Audit, |at| BookEdit::Groups(vec![at])),
        Change::RenameGroup { owner, from, .. } => BookEdit::Groups(
            index
                .owned(owner)
                .iter()
                .copied()
                .filter(|&at| index.all.members[at].group.as_deref() == Some(from.as_str()))
                .collect(),
        ),
        Change::RevokeToken { .. } => BookEdit::Tokens,
        Change::Settings { .. }
        | Change::AssetSeal { .. }
        | Change::BackgroundRate { .. }
        | Change::OpenAssets
        | Change::Updates { .. }
        | Change::Rollout { .. }
        | Change::Intake { .. } => BookEdit::Audit,
        // A relation's own list, with the acting entries `settle_acting`
        // may drop after this edit is chosen (`manage::commit`).
        Change::Share { .. } => BookEdit::Relations(&["shares", "acting"]),
        Change::Assist { .. } => BookEdit::Relations(&["lends", "acting"]),
        Change::Plan { .. } => BookEdit::Relations(&["plans", "acting"]),
        Change::StopActing { .. } => BookEdit::Relations(&["acting"]),
        Change::ShareProject { .. } => BookEdit::Relations(&["projects", "acting"]),
        _ => BookEdit::Full,
    }
}

/// Changes to who may do what with whose machines and projects: members
/// look again and what lost its standing ends (`Hub::relations_changed`),
/// without the passes that follow accounts and machines coming and going.
pub(crate) fn relation(change: &Change) -> bool {
    #[cfg(feature = "change-drill")]
    if FORCE_FULL.with(std::cell::Cell::get) {
        return false;
    }
    matches!(
        change,
        Change::Share { .. }
            | Change::Assist { .. }
            | Change::Plan { .. }
            | Change::StopActing { .. }
            | Change::ShareProject { .. }
    )
}

/// Of a configuration change (`configuration`), the accounts and machines it
/// touches alone, when it alters what no one may see: only the views that
/// show one of them change (`Hub::configuration_changed_for`). None for one
/// that may touch any view, such as a hub setting or a token.
pub(crate) fn touches(account: &AccountName, change: &Change) -> Option<(Vec<AccountName>, Vec<MachineName>)> {
    #[cfg(feature = "change-drill")]
    if FORCE_FULL.with(std::cell::Cell::get) {
        return None;
    }
    match change {
        Change::History { .. }
        | Change::Collab { .. }
        | Change::Profile { .. }
        | Change::MemorySettings { .. }
        | Change::Layer { .. }
        | Change::Subagents { .. } => Some((vec![account.clone()], Vec::new())),
        Change::Group { machine, .. } => Some((Vec::new(), vec![machine.clone()])),
        _ => None,
    }
}

/// Changes that cannot revoke a running call, transfer, machine or account.
pub(crate) fn configuration(change: &Change) -> bool {
    #[cfg(feature = "change-drill")]
    if FORCE_FULL.with(std::cell::Cell::get) {
        return false;
    }
    matches!(
        change,
        Change::History { .. }
            | Change::Collab { .. }
            | Change::Profile { .. }
            | Change::MemorySettings { .. }
            | Change::Layer { .. }
            | Change::Subagents { .. }
            | Change::Group { .. }
            | Change::RenameGroup { .. }
            | Change::RevokeToken { .. }
            | Change::Settings { .. }
            | Change::AssetSeal { .. }
            | Change::BackgroundRate { .. }
            | Change::OpenAssets
            | Change::Updates { .. }
            | Change::Rollout { .. }
            | Change::Intake { .. }
    )
}
