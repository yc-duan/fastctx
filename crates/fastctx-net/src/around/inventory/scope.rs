//! A name is an address. Authorization and the two endpoint identities
//! determine whether an inventory entry can be reused.

use super::{Key, Presence};
use crate::{
    directory::{Assist, Level, View},
    directory_index::{Index, Indexed},
    link::Link,
    sign::PublicKey,
};
use fastctx_types::{
    AccountName, MachineName,
    access::{Purpose, Rights},
};
use jiff::Timestamp;
use std::sync::Arc;

#[derive(PartialEq, Eq)]
pub(super) struct Scope {
    account: (Timestamp, Level),
    requester: (PublicKey, Timestamp, bool),
    pub name: MachineName,
    pub managed: bool,
    added: Timestamp,
    owner: Option<(AccountName, Option<Timestamp>)>,
    rights: Rights,
    assists: Vec<Arc<Assist>>,
}

pub(super) struct Directory {
    view: Arc<View>,
    index: Arc<Index>,
}

impl Directory {
    pub fn of(link: &Link) -> Option<Self> {
        let view = link.last_view()?;
        Some(Self { index: link.view_index(&view), view })
    }

    pub fn get(&self, key: &Key) -> Option<(Scope, Presence)> {
        let index = Indexed::new(&self.view, &self.index);
        let member = index.by_key(&key.machine)?;
        let reader = index.member(&self.view.me)?;
        let account = index.account(&key.account)?;
        index.account_for([&key.account], &self.view.me, &member.name, Purpose::Look)?;
        let rights = index.rights(&key.account, &member.name);
        let now = Timestamp::now();
        let assists = if rights.hands {
            Vec::new()
        } else {
            index
                .assists_by_machine(&member.name)
                .iter()
                .map(|&i| &self.view.assists[i])
                .filter(|grant| grant.account == key.account && grant.live(now))
                .cloned()
                .collect()
        };
        let scope = Scope {
            account: (account.opened, account.level),
            requester: (reader.key, reader.added, reader.logins.contains(&key.account)),
            name: member.name.clone(),
            added: member.added,
            managed: member.managed,
            owner: member.home.as_ref().map(|owner| (owner.clone(), index.account(owner).map(|one| one.opened))),
            rights,
            assists,
        };
        Some((scope, Presence::of(member)))
    }
}
