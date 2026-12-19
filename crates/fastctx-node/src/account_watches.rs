//! The record service accepts subscriptions for the accounts this node
//! can act for. Match their lifetime to the directory, including a login
//! that has been deleted and created again under the same name.

use crate::Node;
use fastctx_net::{directory_index::Indexed, link::Link};
use fastctx_types::access::HubAccount;
use jiff::Timestamp;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use tokio::task::JoinHandle;

struct Watches {
    link: Weak<Link>,
    opened: Timestamp,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Watches {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn reconcile(node: &Arc<Node>, watches: &mut HashMap<HubAccount, Watches>) {
    let mut wanted = HashMap::new();
    for link in node.links() {
        let Some(view) = link.last_view() else { continue };
        let index = link.view_index(&view);
        let directory = Indexed::new(&view, &index);
        for account in directory.acts_for(&view.me) {
            if let Some(one) = directory.account(&account) {
                let scope = HubAccount { hub: view.hub.clone(), account };
                wanted.insert(scope, (one.opened, Arc::downgrade(&link)));
            }
        }
    }
    watches.retain(|scope, held| {
        wanted.get(scope).is_some_and(|(opened, link)| {
            *opened == held.opened && link.ptr_eq(&held.link) && !held.tasks.iter().any(JoinHandle::is_finished)
        })
    });
    for (scope, (opened, link)) in wanted {
        watches.entry(scope.clone()).or_insert_with(|| {
            let tasks = crate::goals::watch_account(node, &scope);
            Watches { link, opened, tasks }
        });
    }
    fastctx_platform::readings::gauge("records.followed_accounts").set(watches.len() as i64);
}

pub(crate) fn start(node: &Arc<Node>) {
    let weak = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let weak = weak.clone();
        async move {
            let Some(node) = weak.upgrade() else { return };
            let mut changes = node.views.subscribe();
            let mut watches = HashMap::new();
            loop {
                reconcile(&node, &mut watches);
                if changes.changed().await.is_err() {
                    return;
                }
            }
        }
    });
}
