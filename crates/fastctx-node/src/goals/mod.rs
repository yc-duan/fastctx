//! Durable goals: account authority, local effects, and lifecycle reconciliation.

mod accepted;
mod archive;
pub(crate) mod calls;
pub(crate) mod colleagues;
pub(crate) mod commands;
pub(crate) mod context;
mod copied;
mod deletion;
pub(crate) mod engine;
mod hold;
pub(crate) mod holding;
pub(crate) mod intents;
pub(crate) mod local;
mod projection;
pub(crate) mod roster;
pub(crate) use local::SCHEMA;
pub(crate) mod lifecycle;
pub(crate) mod operations;
pub(crate) mod past;
pub(crate) mod questions;
pub(crate) mod records;
mod recovery;
pub(crate) mod replies;
pub(crate) mod report_store;
pub(crate) mod reports;
pub(crate) mod review;
pub(crate) mod reviewer;
mod wiring;
pub(crate) use wiring::connected;
pub(crate) mod scope;
pub(crate) mod slash;
mod state;
pub(crate) mod submission;
pub(crate) mod waiting;
pub(crate) mod watch;
mod watching;
pub(crate) use watching::watch_account;
mod words;
pub(crate) use words::older_goal_waits;

use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubAccount;
use fastctx_types::goals::View;
use fastctx_types::layout::Here;
use fastctx_types::{Address, ResidentId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub(crate) struct Services {
    pub records: Arc<dyn records::Records>,
    pub context: Arc<dyn context::Context>,
    pub views: Mutex<BTreeMap<ResidentId, View>>,
    pub changed: tokio::sync::watch::Sender<u64>,
    pub engine: engine::Running,
    pub reviewer: Arc<dyn reviewer::Reviewer>,
    recovering: Mutex<HashMap<Address, bool>>,
    lifecycle: Mutex<HashSet<ResidentId>>,
    projecting: crate::leases::Registry<ResidentId, Arc<tokio::sync::Mutex<()>>>,
    projection_changed: tokio::sync::Notify,
    /// Goals whose reading failed, read again apart until it succeeds
    /// (`watching::refresh_one`).
    retrying: Mutex<HashSet<(HubAccount, String)>>,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            records: Arc::new(records::Unconnected),
            context: Arc::new(context::Unconnected),
            views: Default::default(),
            changed: tokio::sync::watch::channel(0).0,
            engine: Default::default(),
            reviewer: Arc::new(reviewer::Unconnected),
            recovering: Default::default(),
            lifecycle: Default::default(),
            projecting: Default::default(),
            projection_changed: Default::default(),
            retrying: Default::default(),
        }
    }
}

impl Services {
    pub(crate) fn available(&self) -> bool {
        self.records.available() && self.context.available()
    }
}

pub(crate) fn same(node: &Node, first: &Address, second: &Address) -> bool {
    first.resident == second.resident
        && (first.machine == second.machine
            || node.names().names_of(&first.machine).contains(&second.machine)
            || (crate::relocation::here(node, first) && crate::relocation::here(node, second)))
}

pub(crate) fn start(node: &Arc<Node>) {
    projection::start(node);
    if !node.goals.available() {
        return;
    }
    recovery::start(node);
    lifecycle::start(node);
    engine::start(node);
}

/// Account-record content is sent only to a viewer of that account, even for a multi-account conversation.
pub(crate) fn visible(
    node: &Node,
    looker: crate::admission::seen::Looker<'_>,
    resident: &fastctx_types::ResidentId,
    event: &fastctx_types::session::SessionEvent,
) -> bool {
    if let fastctx_types::session::Happened::Heard { notice: Some(notice), .. } = &event.happened
        && let Some(account) = notice.goal_account()
    {
        let _ = account;
        return crate::admission::seen::resident(node, looker, resident);
    }
    let fastctx_types::session::Happened::Changed {
        change: fastctx_types::session::SessionChange::Goal { goal }, ..
    } = &event.happened
    else {
        return true;
    };
    if goal["world"] != true {
        return true;
    }
    crate::admission::seen::resident(node, looker, resident)
}
