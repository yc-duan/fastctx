//! Account-private memory across workbench hosts. Reading uses compact
//! in-process projections. Only the selected computer asks Codex for updates.

mod agent;
mod articles;
mod batch;
mod bridge;
mod cache;
mod context;
mod daily;
mod dream;
mod evidence;
mod feed;
pub(crate) mod files;
mod import;
mod inputs;
mod listing;
mod mail;
mod organize;
mod progress;
mod report;
mod research;
mod source;
mod upgrade;
mod work;
mod worker;

pub(crate) use bridge::tool;
pub(crate) use cache::{Libraries, follow};
pub(crate) use context::{automatic, directory_text, note, prepare, project, search};
pub(crate) use organize::instructions;
pub(crate) use source::{authored_input, served};
pub(crate) use upgrade::schema as heading_schema;

use crate::Node;
use fastctx_net::{
    link::{Link, Status},
    memories,
};
use fastctx_types::{
    MachineName, TownName,
    access::{Acting, HubAccount},
    memories::{Project, Settings},
    residents::About,
};
use jiff::Timestamp;
use std::sync::Arc;

/// Connect a projection to the particular sign-in and connection that
/// authorized it. A reconnect requires an authoritative settings read.
#[derive(Clone, PartialEq, Eq)]
struct Owner {
    account: HubAccount,
    opened: Timestamp,
    connected: Timestamp,
}

fn owner(link: &Link) -> Option<Owner> {
    let Status::Online { since, .. } = link.status() else { return None };
    let view = link.view();
    if !link.view_current() || !view.automatic_memory {
        return None;
    }
    let account = view.me()?.home.clone()?;
    // The settings receipt can arrive before the directory change that
    // withdraws the classic switch. Never spend a turn in that overlap.
    let user = view.account(&account).filter(|a| !a.locked && !a.history)?;
    if !memories::private(&view, &account, &view.me) {
        return None;
    }
    Some(Owner { account: HubAccount { hub: link.hub().clone(), account }, opened: user.opened, connected: since })
}

struct Library {
    link: Arc<Link>,
    owner: Owner,
    revision: u64,
    settings: Settings,
    books: cache::Books,
    articles: articles::Articles,
    files: files::Copies,
    replica: Option<fastctx_content::v2::Library>,
    inbox: bridge::Inbox,
    dream: dream::Control,
    removed: std::sync::atomic::AtomicU64,
}

impl Library {
    fn account(&self) -> &HubAccount {
        &self.owner.account
    }

    fn current(&self, node: &Node) -> bool {
        node.memories.current(self) && owner(&self.link).as_ref() == Some(&self.owner)
    }

    fn device(&self) -> String {
        self.link.view().me().map(fastctx_net::storage::id).unwrap_or_default()
    }

    fn coordinator(&self) -> bool {
        self.settings.runner.worker() == self.device() && self.runner()
    }

    fn assigned(&self, scope: &str) -> bool {
        self.settings.for_scope(scope).worker() == self.device()
    }

    fn runner(&self) -> bool {
        let view = self.link.view();
        view.me().is_some_and(|me| {
            let id = fastctx_net::storage::id(me);
            self.settings.workers().any(|r| r.worker() == id)
                && memories::private(&view, &self.account().account, &view.me)
        })
    }

    fn scope(&self, town: Option<&TownName>) -> Option<Option<Project>> {
        let Some(town) = town else { return Some(None) };
        let view = self.link.view();
        let project = view.project_named(&self.account().account, town)?;
        Some(Some(Project { id: project.town.clone(), name: project.name.clone() }))
    }

    fn permits(&self, machine: &MachineName, acting: &Acting) -> bool {
        let view = self.link.view();
        if !memories::private(&view, &self.account().account, machine) {
            return false;
        }
        match acting {
            Acting::Accounts { accounts } => accounts.as_slice() == std::slice::from_ref(self.account()),
            Acting::Here => view.member(machine).is_some_and(|m| m.logins.len() == 1),
        }
    }

    fn owns(&self, machine: &MachineName, about: &About) -> bool {
        if !about.world_managed()
            || about.side
            || about.born_at < self.owner.opened
            || !self.permits(machine, &about.acting)
        {
            return false;
        }
        if about.born_shared.values().any(Option::is_some) {
            return false;
        }
        match &about.acting {
            Acting::Here => true,
            Acting::Accounts { .. } => about.born_as.as_deref().is_some_and(|birth| {
                matches!(birth, [one] if !one.assisted && one.hub == self.account().hub
                    && one.account == self.account().account && one.generation == self.owner.opened)
            }),
        }
    }
}
