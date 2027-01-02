//! Metadata-only ownership index, rebuilt from committed account records.

use crate::assets::bodies::Bodies;
mod listing;

use fastctx_net::{authorization::Lookup, directory_index::Indexed};
use fastctx_types::{AccountName, Address, MachineName, owned_records::Conversation};
use jiff::Timestamp;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A conversation by the account that opened it, as opened, and its key.
pub(crate) type Identity = (AccountName, Timestamp, String);

#[derive(Default)]
pub(crate) struct Index {
    conversations: BTreeMap<Identity, Arc<Conversation>>,
    residents: BTreeMap<String, BTreeSet<Identity>>,
    addresses: BTreeMap<(MachineName, fastctx_types::ResidentId), BTreeSet<Identity>>,
    inherited: BTreeMap<Address, BTreeSet<Identity>>,
    accounts: BTreeMap<AccountName, BTreeSet<Identity>>,
    machines: BTreeMap<MachineName, BTreeSet<Identity>>,
    /// The hub's bodies, which know the conversations described into one.
    bodies: Option<Arc<Bodies>>,
}

impl Index {
    /// Takes the hub's bodies, once the asset library is open.
    pub(crate) fn attach(&mut self, bodies: Arc<Bodies>) {
        self.bodies = Some(bodies);
    }

    /// The accounts, as opened, that conversations described into a body
    /// keep their records with, removed or not (§29, 2.6).
    pub(crate) fn body_openers(&self) -> std::collections::BTreeSet<(fastctx_types::AccountName, jiff::Timestamp)> {
        self.bodies.as_ref().map(|bodies| bodies.conversation_openers()).unwrap_or_default()
    }

    /// The body the conversation `identity` was described into.
    fn body(&self, identity: &Identity) -> Option<String> {
        self.bodies.as_ref()?.conversation(identity)
    }

    /// Whether the conversation `identity` still has readers to answer: its
    /// opener is the account it was, or it is a body's, whose records stay
    /// its readers' with the opener gone (§29, 2.6).
    pub(crate) fn live<L: Lookup + ?Sized>(&self, directory: &L, identity: &Identity) -> bool {
        directory.find_account(&identity.0).is_some_and(|owner| owner.opened == identity.1)
            || self.body(identity).is_some()
    }

    /// Whether `actor` reads and writes the records of the conversation
    /// `identity`: any by its opener, or those its birth machine is held by,
    /// while its opener is the account it was; a body's by the body's
    /// members too, its opener gone or not (§29, 2.6).
    pub(crate) fn reads(
        &self,
        directory: &Indexed<'_>,
        actor: &AccountName,
        identity: &Identity,
        conversation: &Conversation,
    ) -> bool {
        let opener = directory.account(&identity.0).is_some_and(|owner| owner.opened == identity.1);
        if opener && super::allows(directory, actor, conversation) {
            return true;
        }
        let (Some(body), Some(bodies)) = (self.body(identity), self.bodies.as_ref()) else { return false };
        bodies.member(directory, actor, &body)
    }

    pub(crate) fn of_record(
        &self,
        account: &AccountName,
        opened: Timestamp,
        kind: &str,
        key: &str,
    ) -> Option<&Conversation> {
        let resident = match kind {
            fastctx_types::owned_records::KIND
            | fastctx_types::plan::KIND
            | "goal"
            | "goal_past"
            | fastctx_types::background::BRIEF
            | fastctx_types::background::REVIEW => key,
            fastctx_types::history::RECORD_KIND => key.split_once('/')?.0,
            _ => return None,
        };
        self.conversations.get(&(account.clone(), opened, resident.into())).map(AsRef::as_ref)
    }

    pub(crate) fn take(&mut self, account: &AccountName, opened: Timestamp, key: &str, body: Option<Conversation>) {
        let identity = (account.clone(), opened, key.to_string());
        if let Some(previous) = self.conversations.remove(&identity) {
            for original in previous.inherited() {
                if let Some(keys) = self.inherited.get_mut(original) {
                    keys.remove(&identity);
                    if keys.is_empty() {
                        self.inherited.remove(original);
                    }
                }
            }
            if let Some(keys) = self.residents.get_mut(key) {
                keys.remove(&identity);
                if keys.is_empty() {
                    self.residents.remove(key);
                }
            }
            for machine in std::iter::once(&previous.address.machine).chain(&previous.previous) {
                if let Some(keys) = self.addresses.get_mut(&(machine.clone(), previous.address.resident.clone())) {
                    keys.remove(&identity);
                }
            }
            if let Some(keys) = self.accounts.get_mut(account) {
                keys.remove(&identity);
            }
            if let Some(keys) = previous.shared_on.as_ref().and_then(|machine| self.machines.get_mut(machine)) {
                keys.remove(&identity);
            }
        }
        if let Some(body) = body {
            for machine in std::iter::once(&body.address.machine).chain(&body.previous) {
                self.addresses
                    .entry((machine.clone(), body.address.resident.clone()))
                    .or_default()
                    .insert(identity.clone());
            }
            for original in body.inherited() {
                self.inherited.entry(original.clone()).or_default().insert(identity.clone());
            }
            self.accounts.entry(account.clone()).or_default().insert(identity.clone());
            if let Some(machine) = &body.shared_on {
                self.machines.entry(machine.clone()).or_default().insert(identity.clone());
            }
            self.residents.entry(key.into()).or_default().insert(identity.clone());
            self.conversations.insert(identity, Arc::new(body));
        }
    }

    /// An inherited file never resurrects its source conversation. The
    /// route exists only while a readable fork still holds the release.
    pub(super) fn inherited(
        &self,
        directory: &Indexed<'_>,
        account: &AccountName,
        original: &Address,
    ) -> Result<Option<MachineName>, String> {
        let mut found = None;
        for identity in self.inherited.get(original).into_iter().flatten() {
            let Some(room) = self.conversations.get(identity) else { continue };
            if !self.reads(directory, account, identity, room) {
                continue;
            }
            let Some(arrival) = &room.arrival else { continue };
            let Some(member) = directory.member(&room.address.machine) else { continue };
            if fastctx_net::storage::id(member) != arrival.device {
                continue;
            }
            if found.as_ref().is_some_and(|name| *name != member.name) {
                return Err("the original has ambiguous surviving holders".into());
            }
            found = Some(member.name.clone());
        }
        Ok(found)
    }

    /// Visible records sharing one short id. A caller must still distinguish
    /// different addresses before choosing an owner.
    pub(crate) fn named<'a>(
        &'a self,
        directory: &'a Indexed<'_>,
        account: &'a AccountName,
        id: &str,
    ) -> impl Iterator<Item = &'a Conversation> {
        self.residents.get(id).into_iter().flatten().filter_map(move |identity| {
            let conversation = self.conversations.get(identity)?;
            self.reads(directory, account, identity, conversation).then_some(conversation.as_ref())
        })
    }

    /// The one conversation registered at `address`, whoever owns it.
    pub(crate) fn at(&self, directory: &fastctx_net::directory::Directory, address: &Address) -> Option<&Conversation> {
        let names: Vec<_> = match directory.member(&address.machine) {
            Some(member) => std::iter::once(&member.name).chain(&member.was).collect(),
            None => vec![&address.machine],
        };
        let mut found = names
            .into_iter()
            .filter_map(|name| self.addresses.get(&(name.clone(), address.resident.clone())))
            .flatten()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|identity| self.conversations.get(identity).map(AsRef::as_ref));
        let conversation = found.next()?;
        found.next().is_none().then_some(conversation)
    }

    /// Whether an address belongs to a current account, regardless of the reader's access.
    pub(crate) fn registered_at<L: fastctx_net::authorization::Lookup + ?Sized>(
        &self,
        directory: &L,
        address: &Address,
    ) -> bool {
        let names: Vec<_> = match directory.find_member(&address.machine) {
            Some(member) => std::iter::once(&member.name).chain(&member.was).collect(),
            None => vec![&address.machine],
        };
        names.into_iter().any(|name| {
            self.addresses
                .get(&(name.clone(), address.resident.clone()))
                .is_some_and(|keys| keys.iter().any(|identity| self.live(directory, identity)))
        })
    }

    /// The conversation at `address` whose records `account` reads, and
    /// when its opener's account was opened.
    pub(crate) fn resolve(
        &self,
        directory: &Indexed<'_>,
        account: &AccountName,
        address: &Address,
    ) -> Result<(Conversation, Timestamp), String> {
        let member = directory.find_member(&address.machine);
        let names: Vec<_> = match member {
            Some(member) => std::iter::once(&member.name).chain(&member.was).collect(),
            None => vec![&address.machine],
        };
        let mut candidates = BTreeSet::new();
        for name in names {
            if let Some(keys) = self.addresses.get(&(name.clone(), address.resident.clone())) {
                candidates.extend(keys.iter().cloned());
            }
        }
        let mut found = candidates.into_iter().filter_map(|identity| {
            if !self.live(directory, &identity) {
                return None;
            }
            let conversation = self.conversations.get(&identity)?;
            self.reads(directory, account, &identity, conversation)
                .then(|| (super::verified(directory, conversation), identity.1))
        });
        let conversation = found.next().ok_or("this account has no record of that conversation")?;
        if found.next().is_some() {
            return Err("the conversation address identifies more than one account record".into());
        }
        Ok(conversation)
    }

    /// The conversation `resident` that `account`, as opened, opened, and
    /// whether it was described into a body (`crate::purges`).
    pub(crate) fn opened(
        &self,
        account: &AccountName,
        opened: Timestamp,
        resident: &str,
    ) -> Option<(&Conversation, bool)> {
        let identity = (account.clone(), opened, resident.to_string());
        let conversation = self.conversations.get(&identity)?;
        Some((conversation.as_ref(), self.body(&identity).is_some()))
    }

    /// The conversations `account`, as opened, opened that say they were
    /// born under any of `grants`, found by the hub or still to be found
    /// (`crate::purges`).
    pub(crate) fn born_under(
        &self,
        account: &AccountName,
        opened: Timestamp,
        grants: &[fastctx_types::access::GrantId],
    ) -> Vec<&Conversation> {
        self.accounts
            .get(account)
            .into_iter()
            .flatten()
            .filter(|identity| identity.1 == opened)
            .filter_map(|identity| self.conversations.get(identity).map(AsRef::as_ref))
            .filter(|conversation| {
                [&conversation.birth.born_under, &conversation.birth.claimed_under]
                    .into_iter()
                    .flatten()
                    .any(|grant| grants.contains(grant))
            })
            .collect()
    }

    /// Whether `machine`, by any name it had, registered a conversation.
    pub(crate) fn registered(&self, directory: &fastctx_net::directory::Directory, machine: &MachineName) -> bool {
        let names: Vec<_> = match directory.member(machine) {
            Some(member) => std::iter::once(&member.name).chain(&member.was).collect(),
            None => vec![machine],
        };
        self.addresses.keys().any(|(name, _)| names.contains(&name))
    }
}
