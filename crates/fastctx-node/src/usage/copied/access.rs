//! A retained account record is not a grant on the login that produced it.
//! Match its source and audience before reading and again before returning.
use crate::Node;
use fastctx_net::sign::PublicKey;
use fastctx_types::{
    AccountName, AgentName,
    access::{Acting, HubAccount, HubId, Written},
};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct Access {
    pub hub: HubId,
    pub source: PublicKey,
    added: jiff::Timestamp,
    pub only: Option<HubAccount>,
    pub owner: bool,
    pub records: BTreeMap<String, AccountName>,
}

pub(super) fn check(node: &Node, acting: &Acting, written: &Written, agent: &str, dir: &Path) -> Option<Access> {
    let machine = &written.name;
    let agent: AgentName = agent.parse().ok()?;
    let mut found = None;
    for link in node.links() {
        if written.hub.as_ref().is_some_and(|hub| link.hub_name() != *hub) {
            continue;
        }
        let Some(view) = link.last_view() else { continue };
        let Some(member) = view.member(machine) else { continue };
        if found.is_some() {
            return None;
        }
        let accounts = node.accounts_on(&link, acting);
        let owner = member.home.as_ref().is_some_and(|home| accounts.contains(home));
        let hands = accounts.iter().any(|account| view.rights(account, machine).hands);
        let hub = link.membership().id.clone();
        let only = if hands {
            None
        } else {
            let [account] = accounts.as_slice() else { return None };
            let allowed = view.may_use_login(account, machine, &agent, Some(dir))
                || (view.may_use_login(account, machine, &agent, None)
                    && node.elsewhere.inventory.was_default(&link, member.key, account, agent.as_str(), dir));
            if !allowed {
                return None;
            }
            Some(HubAccount { hub: hub.clone(), account: account.clone() })
        };
        let mut records = BTreeMap::new();
        for account in accounts {
            let opened = view.directory.account(&account)?.opened;
            records
                .insert(fastctx_types::assets::records_key(hub.as_str(), &account, opened.as_millisecond()), account);
        }
        found = Some(Access { hub, source: member.key, added: member.added, only, owner, records });
    }
    found
}
