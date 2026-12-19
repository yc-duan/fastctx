//! A folder has one current path and one identity within its network.
//! Looking up a plan or an individual note never scans the other folders.

use super::state::{Folder, path_key, scope_key};
use fastctx_types::{
    AccountName, Address,
    access::{HubId, TownId},
    replicas::Scope,
};
use std::{collections::BTreeMap, path::Path};

#[derive(Default)]
pub(super) struct Folders {
    paths: BTreeMap<String, Folder>,
    scopes: BTreeMap<(HubId, String), String>,
}

fn identity(folder: &Folder) -> (HubId, String) {
    (folder.account.hub.clone(), scope_key(&folder.scope))
}

impl Folders {
    pub fn get(&self, path: &Path) -> Option<&Folder> {
        self.paths.get(&path_key(path))
    }

    pub fn contains_key(&self, path: &Path) -> bool {
        self.get(path).is_some()
    }

    pub fn values(&self) -> impl Iterator<Item = &Folder> {
        self.paths.values()
    }

    pub fn insert(&mut self, folder: Folder) {
        let path = path_key(&folder.path);
        if let Some(previous) = self.paths.remove(&path) {
            self.scopes.remove(&identity(&previous));
        }
        if let Some(previous) = self.scopes.insert(identity(&folder), path.clone()) {
            self.paths.remove(&previous);
        }
        self.paths.insert(path, folder);
    }

    pub fn remove(&mut self, path: &Path) {
        if let Some(folder) = self.paths.remove(&path_key(path)) {
            self.scopes.remove(&identity(&folder));
        }
    }

    fn lookup(&self, hub: &HubId, key: String) -> Option<&Folder> {
        self.paths.get(self.scopes.get(&(hub.clone(), key))?)
    }

    pub fn scope(&self, hub: &HubId, scope: &Scope) -> Option<&Folder> {
        self.lookup(hub, scope_key(scope))
    }

    pub fn project(&self, hub: &HubId, town: &TownId) -> Option<&Folder> {
        self.lookup(hub, format!("project:{town}"))
    }

    pub fn conversation(&self, hub: &HubId, account: &AccountName, resident: &str) -> Option<&Folder> {
        self.lookup(hub, format!("conversation:{account}:{resident}"))
    }

    pub fn plan(&self, hub: &HubId, account: &AccountName, owner: &Address) -> Option<&Folder> {
        self.conversation(hub, account, owner.resident.as_str()).filter(
            |folder| matches!(&folder.scope, Scope::Conversation { conversation } if &conversation.address == owner),
        )
    }
}
