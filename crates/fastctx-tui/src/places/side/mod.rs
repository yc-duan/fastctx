//! What stands beside a conversation (`world-gui.md`, 侧面板): its plan,
//! its goal, the files it changed, those it works with, what it started
//! that still runs, and where it is. Each is a page of its own, opened over
//! the conversation's.

pub mod agent;
pub mod changes;
pub mod files;
pub mod goal;
pub mod place;
pub mod plan;
pub mod running;
pub mod team;
pub mod usage;
pub mod watch;
mod words;

use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::{AccountName, Address, HubName};

use crate::app::Ctx;
use crate::who;

/// The conversation a side page is of.
#[derive(Clone)]
pub struct Of {
    /// The way to the conversation's page: the last is the conversation's.
    pub crumbs: Vec<String>,
    pub address: Address,
}

impl Of {
    /// The account the conversation works for, where it is one, by its
    /// hub's name: whose plan, goal and settings these are.
    pub fn account(&self, ctx: &Ctx) -> (Option<HubName>, Option<AccountName>) {
        match who::account_of(ctx, &self.address) {
            Some((hub, account)) => (Some(hub), Some(account)),
            None => (None, None),
        }
    }

    /// The account the conversation was opened for, where that is one: the
    /// account its goal is kept for. Where it is not known here, its node
    /// finds it.
    pub fn working_for(&self, ctx: &Ctx) -> Option<HubAccount> {
        match &who::standing(ctx, &self.address)?.about.acting {
            Acting::Accounts { accounts } => match accounts.as_slice() {
                [one] => Some(one.clone()),
                _ => None,
            },
            Acting::Here => None,
        }
    }
}
