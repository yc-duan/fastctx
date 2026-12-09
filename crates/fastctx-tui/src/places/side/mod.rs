//! What stands beside a conversation (`world-gui.md`, 侧面板): its plan,
//! its goal, the files it changed, those it works with, what it started
//! that still runs, and where it is. Each is a page of its own, opened over
//! the conversation's.

pub mod plan;
mod words;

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
}
