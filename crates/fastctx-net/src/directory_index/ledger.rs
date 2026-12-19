//! Project ledger projections depend on the machines an account may use.
//! A directory index belongs to one authority snapshot. Ownership, aliases,
//! shares, roles and account incarnations change with a new index.

use super::Indexed;
use crate::authorization::Action;
use crate::ledger::{reader_digest, reader_suffix};
use fastctx_types::{AccountName, MachineName};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Inputs to the canonical project projection. A requesting device's
/// additional visibility applies only to a direct read, never to this set.
#[derive(Debug)]
pub struct LedgerReader {
    pub machines: Arc<BTreeSet<MachineName>>,
    pub digest: Vec<u8>,
    pub suffix: String,
}

impl<'a> Indexed<'a> {
    /// The view for this account on all its projects, shared by concurrent
    /// reads. Unknown and locked accounts do not allocate cache entries.
    pub fn ledger_reader(&self, name: &AccountName) -> Option<&'a LedgerReader> {
        let &position = self.accounts_named(name).first()?;
        if self.all.accounts[position].locked {
            return None;
        }
        Some(self.index.ledger_readers[position].get_or_init(|| {
            let machines = self.work_machines(name);
            let digest = reader_digest(&machines);
            let suffix = reader_suffix(&digest);
            Box::new(LedgerReader { machines: Arc::new(machines), digest, suffix })
        }))
    }

    /// The asking machine may also see its own current and former names.
    pub fn ledger_machines(&self, account: &AccountName, from: &MachineName) -> Arc<BTreeSet<MachineName>> {
        let mut result = self.ledger_reader(account).map(|reader| reader.machines.clone()).unwrap_or_default();
        if let Some(member) = self.member(from)
            && !result.contains(&member.name)
        {
            let added = Arc::make_mut(&mut result);
            added.insert(member.name.clone());
            added.extend(member.was.iter().cloned());
        }
        result
    }

    fn work_machines(&self, account: &AccountName) -> BTreeSet<MachineName> {
        let mut result = BTreeSet::new();
        let mut check = |at: usize| {
            let member = &self.all.members[at];
            if self.authorize(account, Action::Work(&member.name)).is_ok() {
                result.insert(member.name.clone());
                result.extend(member.was.iter().cloned());
            }
        };
        // Only a super administrator can have implicit access to machines
        // outside the ownership and share lists. Work still decides each one.
        if self.is_super(account) {
            for at in 0..self.all.members.len() {
                check(at);
            }
        } else {
            for &at in self.owned(account) {
                check(at);
            }
            for &at in self.shares_by_account(account) {
                if let Some(position) = self.position(&self.all.shares[at].machine) {
                    check(position);
                }
            }
        }
        result
    }
}
