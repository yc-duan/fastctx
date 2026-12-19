//! The sources that can affect an active memory library. A new source may
//! require another inventory after this turn. Losing one invalidates the
//! current turn and the cached books immediately.

use fastctx_net::{
    authorization::Action,
    directory::Directory,
    directory_index::{Index, Indexed},
    sign::PublicKey,
    storage,
};
use fastctx_types::{AccountName, MachineName, TownName, access::TownId};
use jiff::Timestamp;
use std::collections::BTreeMap;

#[derive(PartialEq, Eq)]
struct Registration {
    key: PublicKey,
    added: Timestamp,
    single_login: bool,
    shared: bool,
}

#[derive(PartialEq, Eq)]
pub(super) struct Inputs {
    devices: BTreeMap<MachineName, Registration>,
    projects: BTreeMap<TownId, TownName>,
}

impl Inputs {
    pub fn of(directory: &Directory, account: &AccountName) -> Self {
        let index = Index::new(directory);
        let indexed = Indexed::new(directory, &index);
        let devices = directory
            .members
            .iter()
            .filter(|m| storage::owned(m, account))
            .map(|m| {
                let shared =
                    indexed.shares_by_machine(&m.name).iter().any(|i| directory.shares[*i].account != *account);
                let registration =
                    Registration { key: m.key, added: m.added, single_login: m.logins.len() == 1, shared };
                (m.name.clone(), registration)
            })
            .collect();
        let projects = directory
            .projects
            .iter()
            .filter(|p| indexed.authorize(account, Action::Project(&p.town)).is_ok())
            .map(|p| (p.town.clone(), p.name.clone()))
            .collect();
        Self { devices, projects }
    }

    pub fn retains(&self, prior: &Self) -> bool {
        prior.devices.iter().all(|(k, v)| self.devices.get(k) == Some(v))
            && prior.projects.iter().all(|(k, v)| self.projects.get(k) == Some(v))
    }
}
