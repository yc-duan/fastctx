//! An entry may wait for signature checks or for another project writer.
//! Capture the eligible accounts before dispatch and recheck membership
//! at publication. Older clients identify only their machine.

use crate::{origin::Origin, store::Snapshot};
use fastctx_net::authorization::Action;
use fastctx_types::{AccountName, access::TownId};
use jiff::Timestamp;

pub(crate) struct Author {
    pub origin: Origin,
    identities: Vec<(AccountName, Timestamp)>,
}

impl Author {
    pub(crate) fn capture(store: &Snapshot, origin: Origin, town: &TownId, account: Option<&AccountName>) -> Self {
        let index = store.indexed();
        let candidates = match account {
            Some(account) => std::collections::BTreeSet::from([account.clone()]),
            None => index.acts_for(&origin),
        };
        let identities = candidates
            .into_iter()
            .filter_map(|name| {
                index.authorize(&name, Action::ActFor(&origin)).ok()?;
                index.authorize(&name, Action::Project(town)).ok()?;
                let opened = index.account(&name)?.opened;
                Some((name, opened))
            })
            .collect();
        Self { origin, identities }
    }

    pub(super) fn check(&self, store: &Snapshot, town: &TownId) -> Result<(), String> {
        let directory = store.indexed();
        self.origin.check_indexed(&directory)?;
        if self.identities.iter().any(|(name, opened)| {
            directory.account(name).is_some_and(|a| a.opened == *opened)
                && directory.authorize(name, Action::ActFor(&self.origin)).is_ok()
                && directory.authorize(name, Action::Project(town)).is_ok()
        }) {
            Ok(())
        } else {
            Err("project access changed before the entry could be saved".into())
        }
    }
}
