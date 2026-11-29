//! How often the owners looked and what they found, counted beside the
//! World's records (`owner-checks.json`): the looks are the comparisons
//! made, and each finding is work that waited with nothing set to do it
//! (`laws`), or a conversation's state that said other than its records for
//! a while (`shadow`, the findings named `shadow.…`). With every asking
//! arriving and every change of state following what was recorded, the
//! findings stay at none; the file is how a machine that ran for weeks says
//! so. Nothing of it leaves this machine.

use crate::Node;
use fastctx_platform::Permissions;
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use fastctx_types::checks::{Finding, OwnerChecks};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

const FILE: &str = "owner-checks.json";
/// The latest findings kept.
const FOUND_KEPT: usize = 20;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Counted {
    /// When counting began.
    since: Option<Timestamp>,
    /// Looks taken.
    looks: u64,
    /// Findings, by the law they were of.
    found: BTreeMap<String, u64>,
    /// The latest findings: when, of which conversation, of which law; the
    /// oldest first.
    latest: Vec<(Timestamp, String, String)>,
}

/// Looks taken since they were last written.
static LOOKS: AtomicU64 = AtomicU64::new(0);
/// One writer of the file at a time.
static WRITING: Mutex<()> = Mutex::new(());

/// Counts a look.
pub(super) fn looked() {
    LOOKS.fetch_add(1, Ordering::Relaxed);
}

/// Counts a finding of `law` in `id`, and writes the counts.
pub(super) fn found(node: &Node, id: &ResidentId, law: &'static str) {
    write(node, |counted| {
        *counted.found.entry(law.to_string()).or_default() += 1;
        counted.latest.push((Timestamp::now(), id.to_string(), law.to_string()));
        if counted.latest.len() > FOUND_KEPT {
            counted.latest.remove(0);
        }
    });
}

/// Writes the looks counted so far: as an owner ends, so not at each look.
pub(super) fn keep(node: &Node) {
    write(node, |_| {});
}

/// What the file counted, with the looks not written yet, for the node's
/// checks.
pub(super) fn told(node: &Node) -> OwnerChecks {
    // Read as no writer moves looks from memory into the file meanwhile.
    let writing = WRITING.lock();
    let counted: Counted = fastctx_platform::disk::read(node.world.path().join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let unwritten = LOOKS.load(Ordering::Relaxed);
    drop(writing);
    let latest = counted.latest.into_iter().map(|(at, conversation, law)| Finding { at, conversation, law });
    OwnerChecks {
        since: counted.since,
        looks: counted.looks + unwritten,
        found: counted.found,
        latest: latest.collect(),
    }
}

fn write(node: &Node, change: impl FnOnce(&mut Counted)) {
    let _writing = WRITING.lock();
    let file = node.world.path().join(FILE);
    let mut counted: Counted = match fastctx_platform::disk::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Counted::default(),
        Err(error) => {
            node.log.line(format_args!("the owners' counts are not read: {error}"));
            return;
        }
    };
    counted.since.get_or_insert_with(Timestamp::now);
    let looks = LOOKS.swap(0, Ordering::Relaxed);
    counted.looks += looks;
    change(&mut counted);
    let written = serde_json::to_vec(&counted)
        .map_err(std::io::Error::other)
        .and_then(|bytes| fastctx_platform::publish(&file, &bytes, Permissions::Private));
    if let Err(error) = written {
        // The looks go into the next write; what was found is in the log.
        LOOKS.fetch_add(looks, Ordering::Relaxed);
        node.log.line(format_args!("the owners' counts are not written: {error}"));
    }
}
