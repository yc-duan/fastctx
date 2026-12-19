//! Copy candidates while holding the ownership index, then resolve reader
//! visibility outside it. Frozen body membership can require storage I/O.

use super::{Arc, BTreeMap, BTreeSet, Bodies, Identity, Index, Indexed};
use fastctx_types::{AccountName, owned_records::Conversation};
use jiff::Timestamp;

pub(crate) struct Candidates {
    records: Vec<(Arc<Conversation>, Timestamp)>,
    bodies: Option<Arc<Bodies>>,
    associations: BTreeMap<Identity, String>,
}

impl Index {
    /// A working copy always needs a current opener and a device with
    /// direct access. Membership of a frozen body alone cannot qualify.
    pub(crate) fn copies(&self, directory: &Indexed<'_>, account: &AccountName) -> Candidates {
        self.candidates(directory, account, None)
    }

    /// A record read may also cover a body that outlived its opener.
    pub(crate) fn listing(&self, directory: &Indexed<'_>, account: &AccountName) -> Candidates {
        self.candidates(directory, account, self.bodies.clone())
    }

    fn candidates(&self, directory: &Indexed<'_>, account: &AccountName, bodies: Option<Arc<Bodies>>) -> Candidates {
        let associations = bodies.as_ref().map(|bodies| bodies.conversations()).unwrap_or_default();
        let mut keys: BTreeSet<&Identity> = self.accounts.get(account).into_iter().flatten().collect();
        keys.extend(associations.keys());
        let own = directory.owned(account).iter().map(|&at| &directory.all.members[at].name);
        let shared = directory.shares_by_account(account).iter().map(|&at| &directory.all.shares[at].machine);
        for name in own.chain(shared) {
            let Some(member) = directory.member(name) else { continue };
            for alias in std::iter::once(&member.name).chain(&member.was) {
                if let Some(ids) = self.machines.get(alias) {
                    keys.extend(ids);
                }
            }
        }
        let records =
            keys.into_iter().filter_map(|id| self.conversations.get(id).map(|entry| (entry.clone(), id.1))).collect();
        Candidates { records, bodies, associations }
    }
}

impl Candidates {
    pub(crate) fn visible(
        self,
        directory: &Indexed<'_>,
        actor: &AccountName,
    ) -> Result<Vec<(Conversation, Timestamp)>, String> {
        let mut membership = BTreeMap::new();
        let mut result = Vec::new();
        for (conversation, opened) in self.records {
            let current = directory.account(&conversation.account).is_some_and(|a| a.opened == opened);
            if !current || !super::super::allows(directory, actor, &conversation) {
                let Some(bodies) = &self.bodies else { continue };
                let Some(reader) = directory.account(actor).filter(|a| !a.locked) else { continue };
                let key = (conversation.account.clone(), opened, conversation.address.resident.to_string());
                let Some(body) = self.associations.get(&key) else { continue };
                let member = match membership.entry(body) {
                    std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        let members = bodies.members(directory, body).map_err(|error| error.to_string())?;
                        *entry.insert(members.contains(&format!("{actor}@{}", reader.opened.as_millisecond())))
                    }
                };
                if !member {
                    continue;
                }
            }
            result.push((super::super::verified(directory, &conversation), opened));
        }
        Ok(result)
    }
}
