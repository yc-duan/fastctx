//! Hand off standalone history without changing its reader before all versions arrive.

mod access;
pub(crate) use access::authorize;
pub(crate) mod archive;
pub(crate) mod copies;
pub(crate) mod limits;
mod replay;
pub(crate) mod state;
mod worker;
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::{history::Scope, replicas};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Weak},
};
pub(crate) use worker::schedule;

#[derive(Default)]
pub(crate) struct Imports {
    gates: Mutex<HashMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>,
    copies: Mutex<BTreeMap<PathBuf, Scope>>,
    work: Mutex<worker::Work>,
    wake: tokio::sync::Notify,
}

pub(crate) async fn lock(node: &Node, scope: &Scope) -> tokio::sync::OwnedMutexGuard<()> {
    let path = super::local_copy::folder(node, scope);
    let gate = {
        let mut gates = node.history_imports.gates.lock();
        gates.retain(|_, gate| gate.strong_count() > 0);
        match gates.get(&path).and_then(Weak::upgrade) {
            Some(gate) => gate,
            None => {
                let gate = Arc::new(tokio::sync::Mutex::new(()));
                gates.insert(path, Arc::downgrade(&gate));
                gate
            }
        }
    };
    gate.lock_owned().await
}

/// A standalone shelf stays locked while it is read or changed, including
/// the period before the last batch is handed to the hub. Once the account
/// owns the shelf, the hub checks revisions and orders writes. No request to
/// it should serialize this project's other readers behind a network wait.
pub(super) struct Local {
    _guard: tokio::sync::OwnedMutexGuard<()>,
    pub pending: bool,
}

pub(super) async fn local(node: &Node, scope: &Scope) -> Option<Local> {
    let guard = lock(node, scope).await;
    let standalone = !node.connected_anywhere();
    let pending = pending(node, scope);
    (standalone || pending).then_some(Local { _guard: guard, pending })
}

pub(crate) fn pending(node: &Node, scope: &Scope) -> bool {
    let pending = !node.links().is_empty()
        && match scope {
            Scope::Conversation { machine, .. } => {
                node.is_me(machine) && state::pending(&super::local::directory(node, scope))
            }
            Scope::Project { project } => crate::ledger::carry::pending(&node.world, project),
        };
    let path = super::local_copy::folder(node, scope);
    let mut copies = node.history_imports.copies.lock();
    if pending {
        copies.insert(path, scope.clone());
    } else {
        copies.remove(&path);
    }
    pending
}

/// A local source must not be overwritten or edited while it is handed to its hub.
pub(crate) fn settling(node: &Node, scope: &replicas::Scope) -> bool {
    let scope = match scope {
        replicas::Scope::Project { name, .. } => Scope::Project { project: name.clone() },
        replicas::Scope::Conversation { conversation } => Scope::Conversation {
            resident: conversation.address.resident.clone(),
            machine: conversation.address.machine.clone(),
        },
    };
    pending(node, &scope)
}

pub(crate) fn writing() -> fastctx_types::ipc::Failure {
    fastctx_types::ipc::Failure::not_run("this history is being imported; try writing again after the import finishes")
}
