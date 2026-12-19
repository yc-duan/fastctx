//! Inventory announcements. Computers and mobile devices share the
//! authorized reads and cache in the network library.

use crate::Node;
use fastctx_net::{around::inventory::Inventory, link::Link};
use fastctx_platform::sync::Mutex;
use fastctx_types::access::{HubId, Written};
use std::{
    collections::HashMap,
    sync::{
        Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(crate) struct Answers {
    pub inventory: Inventory,
    offered: Mutex<HashMap<HubId, u64>>,
    here: AtomicU64,
    book_told: Mutex<Option<(std::time::Instant, u64)>>,
}

impl Answers {
    pub fn new(node: Weak<Node>) -> Self {
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_micros()).unwrap_or(u64::MAX));
        Self {
            inventory: Inventory::new(Duration::from_secs(30), move || {
                if let Some(node) = node.upgrade() {
                    node.topics.changed(fastctx_types::topics::LOGINS_ELSEWHERE);
                }
            }),
            offered: Mutex::default(),
            here: AtomicU64::new(started),
            book_told: Mutex::default(),
        }
    }
}

/// A project edit or a new machine need not prompt every other reader to
/// fetch this machine's inventory. Announce changes in its own grants only.
/// Each request still uses the live directory for authorization.
pub(crate) fn directory_changed(node: &Node, link: &Link) {
    use std::hash::{Hash as _, Hasher as _};
    let view = link.view();
    let local = view.me().map(|me| (&me.home, &me.logins, me.managed));
    let shares: Vec<_> = view.shares.iter().filter(|share| share.machine == view.me).collect();
    let assists: Vec<_> = view.assists.iter().filter(|grant| grant.machine == view.me).collect();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(&(local, shares, assists)).unwrap_or_default().hash(&mut hasher);
    let now = hasher.finish();
    if node.elsewhere.offered.lock().insert(view.hub.clone(), now).is_some_and(|old| old != now) {
        changed_here(node);
    }
    node.elsewhere.inventory.observe(link, true);
}

pub(crate) fn view_changed(node: &Node, link: &Link) {
    node.elsewhere.inventory.observe(link, false);
}

pub(crate) fn moved(node: &Node, machine: &Written) {
    if let Ok(links) = node.locate(machine) {
        for link in links {
            node.elsewhere.inventory.edited(&link, &machine.name);
        }
    }
}

/// What this machine answers of its agents and logins changed: its number
/// moves, and the hubs are told it with the next heartbeat. Not told at
/// once: a scan changes them every moment, and telling at each would keep
/// the heartbeat itself from going (codex-580b4d87).
pub(crate) fn changed_here(node: &Node) {
    node.elsewhere.here.fetch_add(1, Ordering::AcqRel);
}

/// The number this machine's agents and logins stand at, told the hubs with
/// each heartbeat.
pub(crate) fn here(node: &Node) -> u64 {
    node.elsewhere.here.load(Ordering::Acquire)
}

/// How long a moved number of this machine's book waits before it is told:
/// a machine at work writes its book many times a minute, and a reader of it
/// reads it again at most this often (it read it every half minute before).
const BOOK_TOLD_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// The numbers this machine's answers to others stand at, as its heartbeat
/// tells them (`fastctx_types::numbers`): its logins and updates at once,
/// its book at most every
/// `BOOK_TOLD_EVERY`.
pub(crate) fn told_numbers(node: &Node) -> fastctx_types::numbers::Numbers {
    let book = node.topics.number(fastctx_types::topics::BOOK);
    let book = {
        let mut told = node.elsewhere.book_told.lock();
        match *told {
            Some((at, was)) if was != book && at.elapsed() < BOOK_TOLD_EVERY => was,
            Some((_, was)) if was == book => was,
            _ => {
                *told = Some((std::time::Instant::now(), book));
                book
            }
        }
    };
    fastctx_types::numbers::Numbers {
        logins: Some(here(node)),
        book: Some(book),
        updates: Some(node.topics.number(fastctx_types::topics::UPDATE)),
        sentinels: None,
    }
}
