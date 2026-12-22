//! Quota readings belong to an identified account, never just its directory.
use crate::Node;
use fastctx_types::logins::Identity;
use jiff::Timestamp;
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

pub(crate) fn key(identity: &Identity, anonymous_generation: &impl serde::Serialize) -> String {
    let named = identity.email.is_some() || identity.organization.is_some();
    let bytes = serde_json::to_vec(&(
        identity.logged_in,
        &identity.method,
        &identity.email,
        &identity.organization,
        (!named).then_some(anonymous_generation),
    ))
    .expect("account identity serializes");
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn select(node: &Node, agent: &str, dir: &Path, account: String, at: Timestamp) -> std::io::Result<()> {
    let path = super::ledger(node, agent, dir);
    if super::open::ledger(node, &path).selected(&account, at) {
        return Ok(());
    }
    super::with_book(node, &path, |book| {
        if book.accounts.last().is_some_and(|(since, old)| *since > at || *old == account) {
            return Ok(());
        }
        book.commit(&path, super::Entry::Account { at, account, subscription: None })
    })
}

pub(crate) fn at(node: &Node, agent: &str, dir: &Path, at: Timestamp) -> std::io::Result<Option<String>> {
    super::with_book(node, &super::ledger(node, agent, dir), |book| Ok(book.account_at(at)))
}

pub(crate) fn first(node: &Node, agent: &str, dir: &Path) -> std::io::Result<Option<String>> {
    let path = super::ledger(node, agent, dir);
    if let Some(first) = super::open::ledger(node, &path).first() {
        return Ok(first);
    }
    super::with_book(node, &path, |book| Ok(book.accounts.first().map(|(_, key)| key.clone())))
}

/// Add a dated plan boundary only when the selected account or its tier changes.
/// Existing token-only history has no reliable provider or speed information.
pub(crate) fn update_plan(
    node: &Node,
    dir: &Path,
    expected: Option<&str>,
    base: Option<fastctx_types::usage::Usd>,
) -> io::Result<bool> {
    let path = super::ledger(node, "codex", dir);
    let ledger = super::open::ledger(node, &path);
    if !ledger.matches_plan(expected, base) {
        ledger.apply(node, &path, |book| {
            let Some((_, account)) = book.accounts.last() else {
                return if base.is_none() {
                    Ok(())
                } else {
                    Err(io::Error::other("the Codex account has not been identified"))
                };
            };
            if expected.is_some_and(|id| id != account) {
                return Err(io::Error::other("the Codex login changed while reading its plan"));
            }
            if book.subscription.map(|s| s.base) != base {
                let at = Timestamp::now();
                let subscription = base.map(|base| super::codex_price::Subscription { base, since: at });
                book.commit(&path, super::Entry::Account { at, account: account.to_owned(), subscription })?;
                node.usage.measuring.lock().remove(&path);
                node.usage.told.forget(&path);
            }
            Ok(())
        })?;
    }
    Ok(base.is_some())
}

pub(crate) fn subscription(
    node: &std::sync::Arc<Node>,
    dir: &Path,
    account: &str,
    base: Option<fastctx_types::usage::Usd>,
) -> io::Result<bool> {
    if update_plan(node, dir, Some(account), base)? {
        node.usage.prices.refresh(node);
        super::stir(node, "codex", dir);
    }
    Ok(base.is_some())
}
