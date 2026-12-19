//! Keeps failed acquisitions visible and spaces automatic attempts across restarts.

use fastctx_types::update::{Failed, FailureReason, Via, release};
use serde::{Deserialize, Serialize};

use crate::Node;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Attempt {
    pub version: Option<String>,
    pub delay: fastctx_update::retry::Retry,
    pub failed: Option<Failed>,
}

impl Attempt {
    pub(super) fn delay_for(&self, failure: &Failed) -> Option<&fastctx_update::retry::Retry> {
        (self.version.as_deref() == Some(&failure.version)).then_some(&self.delay)
    }
}

/// A manual or background download satisfied the waiting step. Keep the
/// intent until the interface acknowledges the installation.
pub(super) fn downloaded(node: &Node, version: &str, target: &str) {
    let mut held = node.updates.held.lock();
    if held.attempt.version.as_deref() == Some(version)
        && held.attempt.failed.as_ref().is_some_and(|f| f.version == version && f.target == target)
        && held.attempt.delay.next.take().is_some()
    {
        save(node, &held.attempt);
    }
}

pub(super) fn save(node: &Node, attempt: &Attempt) {
    if let Err(error) = super::keep(node, "attempt.json", attempt) {
        node.log.line(format_args!("keeping the update attempt: {error}"));
    }
    node.topics.changed(fastctx_types::topics::UPDATE);
}

/// The first wait after a failure only for want of the line to the hub: the
/// network is asked again soon after the line is back (an update does not
/// begin while it is down), not an hour on, as when a room's machines all
/// come up at once and their lines come and go.
const UNCONNECTED: std::time::Duration = std::time::Duration::from_secs(120);

pub(super) fn failed(node: &Node, failure: Failed) {
    let unconnected = matches!(&failure.reason, Some(FailureReason::Sources { sources })
        if sources.iter().any(|source| source.via == Via::Network && source.unconnected));
    let mut held = node.updates.held.lock();
    if held.attempt.version.as_deref() != Some(&failure.version) {
        held.attempt.version = Some(failure.version.clone());
        held.attempt.delay = Default::default();
    }
    if unconnected {
        held.attempt.delay.postpone_from(jiff::Timestamp::now(), UNCONNECTED);
    } else {
        held.attempt.delay.postpone(jiff::Timestamp::now());
    }
    held.attempt.failed = Some(failure);
    save(node, &held.attempt);
}

pub(super) fn begin(node: &Node, version: &str) -> Option<u32> {
    let mut held = node.updates.held.lock();
    if held.attempt.version.as_deref() == Some(version) {
        if !held.attempt.delay.ready(jiff::Timestamp::now()) {
            return None;
        }
    } else {
        held.attempt.version = Some(version.to_string());
        held.attempt.delay = Default::default();
    }
    // Reserve this attempt while its manifest is resolved, before fetching is set.
    held.attempt.delay.next = jiff::Timestamp::now().checked_add(std::time::Duration::from_secs(3600)).ok();
    save(node, &held.attempt);
    Some(held.attempt.delay.attempts)
}

/// Gives back the attempt reserved for `version`, as while it waits for
/// someone to sign in: a node started again meanwhile begins it at once and
/// waits again, rather than an hour on. Only Windows waits for a sign-in.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn give_back(node: &Node, version: &str) {
    let mut held = node.updates.held.lock();
    if held.attempt.version.as_deref() == Some(version) && held.attempt.failed.is_none() {
        held.attempt.delay.next = None;
        save(node, &held.attempt);
    }
}

pub(super) fn complete(node: &Node, version: &str) {
    let mut held = node.updates.held.lock();
    let taken = |candidate: &str| release(version).is_some() && release(version) >= release(candidate);
    let mut changed = false;
    if held.attempt.failed.as_ref().is_some_and(|failure| taken(&failure.version)) {
        held.attempt.failed = None;
        changed = true;
    }
    if held.attempt.version.as_deref().is_some_and(taken) {
        held.attempt.version = None;
        held.attempt.delay = Default::default();
        changed = true;
    }
    if changed {
        save(node, &held.attempt);
    }
}
