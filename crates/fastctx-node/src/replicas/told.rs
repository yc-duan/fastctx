//! Route working-copy outcomes back to their next eligible command, even
//! when its conversation lives on another machine. The short resident id
//! alone is only unique on that conversation's home machine.

use super::state::Copy;
use crate::{Node, ledger::names::Place};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    Address, TownName,
    access::{Acting, HubAccount},
    replicas::{Document, Scope},
};
use std::collections::VecDeque;
use std::sync::Weak;

/// How many tellings are kept at most; past it the oldest go, the log
/// having said each.
const KEPT: usize = 256;

/// How long a telling is kept for the conversations it is of.
const KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Whom a telling is for.
#[derive(Clone)]
pub(super) enum Of {
    Conversation { owner: Address, account: HubAccount, opened: jiff::Timestamp },
    Project(Place),
    Account(HubAccount, jiff::Timestamp),
}

impl Of {
    pub(super) fn document(copy: &Copy) -> Self {
        let hub = &copy.account.hub;
        let owner = match &copy.head.document {
            Document::Plan { owner } => owner,
            Document::History { scope: Scope::Conversation { conversation }, .. } => &conversation.address,
            Document::History { scope: Scope::Project { town, .. }, .. } => {
                return Self::Project(Place { hub: hub.clone(), town: town.clone() });
            }
        };
        Self::Conversation {
            owner: owner.clone(),
            account: HubAccount { hub: hub.clone(), account: copy.head.owner.clone() },
            opened: copy.head.opened,
        }
    }
}

struct Telling {
    at: std::time::Instant,
    of: Of,
    said: String,
    waiting: Option<Weak<()>>,
}

impl Telling {
    fn current(&self) -> bool {
        self.at.elapsed() < KEPT_FOR && self.waiting.as_ref().is_none_or(|item| item.strong_count() > 0)
    }
}

#[derive(Default)]
pub(crate) struct Tellings(Mutex<VecDeque<Telling>>);

impl Tellings {
    pub(super) fn push(&self, copy: &Copy, said: String) {
        self.keep(Of::document(copy), said, None);
    }

    pub(super) fn waiting(&self, of: Of, said: String, task: Weak<()>) {
        self.keep(of, said, Some(task));
    }

    /// Keeps `said` for the conversations of the project `town`.
    pub(crate) fn pending_project(&self, place: Place, said: String, task: Weak<()>) {
        self.keep(Of::Project(place), said, Some(task));
    }

    pub(crate) fn push_project(&self, place: &Place, said: String) {
        self.keep(Of::Project(place.clone()), said, None);
    }

    pub(crate) fn push_account(&self, node: &Node, account: &HubAccount, said: String) {
        let Some(link) = node.link_of(&account.hub) else { return };
        if let Some(current) = link.view().account(&account.account) {
            self.keep(Of::Account(account.clone(), current.opened), said, None);
        }
    }

    fn keep(&self, of: Of, said: String, waiting: Option<Weak<()>>) {
        let mut kept = self.0.lock();
        kept.retain(Telling::current);
        while kept.len() >= KEPT {
            kept.pop_front();
        }
        kept.push_back(Telling { at: std::time::Instant::now(), of, said, waiting });
    }

    /// Keep an unmatched notification for a later command of its owner.
    /// All disk reads and permission checks precede the queue lock.
    pub(crate) fn take(&self, node: &Node, owner: &Address, town: Option<&TownName>, acting: &Acting) -> Vec<String> {
        if self.0.lock().is_empty() {
            return Vec::new();
        }
        let names = node.names();
        let mut accounts = Vec::new();
        let mut projects = Vec::new();
        let local = node.is_me(&owner.machine);
        for link in node.links() {
            let view = link.view();
            for name in node.accounts_on(&link, acting) {
                let Some(account) = view.account(&name) else { continue };
                let hub = link.hub().clone();
                if !local
                    && let Some(town) = town
                    && let Some(project) = view.project_named(&name, town)
                {
                    projects.push(Place { hub: hub.clone(), town: project.town.clone() });
                }
                accounts.push((HubAccount { hub, account: name }, account.opened));
            }
        }
        if local
            && let Some(town) = town
            && let Ok(Some(place)) = crate::ledger::names::place(&node.world, town)
            && crate::town::access::permits_at(node, acting, town, Some(&place)).is_ok_and(|allowed| allowed)
        {
            projects.push(place);
        }
        let matches = |account: &HubAccount, opened: &jiff::Timestamp| {
            accounts.iter().any(|(a, at)| a == account && at == opened)
        };
        let mut taken = Vec::new();
        self.0.lock().retain_mut(|telling| {
            if !telling.current() {
                return false;
            }
            let ours = match &telling.of {
                Of::Conversation { owner: recipient, account, opened } => {
                    names.same_address(recipient, owner) && matches(account, opened)
                }
                Of::Project(place) => projects.contains(place),
                Of::Account(account, opened) => {
                    local
                        && matches!(acting, Acting::Accounts { accounts } if accounts.len() == 1)
                        && matches(account, opened)
                }
            };
            if ours {
                taken.push(std::mem::take(&mut telling.said));
            }
            !ours
        });
        taken
    }
}
