//! How often a stream is given a new epoch where it would only send again
//! what the hub refused there twice (`Library::refused_again`): once in a
//! while, not each time its device asks. A device that never gives up a
//! refused record asks every few seconds, and each epoch opened for it
//! lengthens the stream's succession for good. Once in a while all the same,
//! and again after the hub starts, so that what the hub would take by then
//! (a hub upgraded to know a newer record, say) still goes.
//!
//! A device of a release before counts the epoch it is not given as its
//! pass's failure, as it counts any failure, and tries again. The hub's
//! operator can have every such epoch opened as asked, as before, with
//! `{ "renewals": "every" }` in `earlier-ways.json` in the hub's directory,
//! read once as the hub starts.

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long after one such epoch a stream is given the next.
const EVERY: Duration = Duration::from_secs(6 * 3600);

/// The streams remembered at once; past it, the one given its epoch longest
/// ago is forgotten.
const KEPT: usize = 4096;

/// When each stream was last given such an epoch.
pub(crate) struct Renewals {
    /// Every such epoch is opened as asked, the operator having asked so.
    every: bool,
    given: Mutex<HashMap<(String, String), Instant>>,
}

impl Renewals {
    /// The hub's, its operator's word on it read from `dir`.
    pub(crate) fn open(dir: &Path) -> Self {
        let every = fastctx_platform::disk::read(dir.join("earlier-ways.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|ways| ways.get("renewals").and_then(serde_json::Value::as_str) == Some("every"));
        Self { every, given: Mutex::default() }
    }

    /// Whether every such epoch is opened as asked.
    pub(crate) fn every(&self) -> bool {
        self.every
    }

    /// Whether `stream` of `scope` may be given one such epoch now.
    pub(crate) fn may(&self, scope: &str, stream: &str) -> bool {
        let mut given = self.given.lock();
        let now = Instant::now();
        given.retain(|_, at| now.duration_since(*at) < EVERY);
        !given.contains_key(&(scope.to_string(), stream.to_string()))
    }

    /// `stream` of `scope` was given one such epoch.
    pub(crate) fn gave(&self, scope: &str, stream: &str) {
        let mut given = self.given.lock();
        if given.len() >= KEPT
            && let Some(oldest) = given.iter().min_by_key(|(_, at)| **at).map(|(stream, _)| stream.clone())
        {
            given.remove(&oldest);
        }
        given.insert((scope.to_string(), stream.to_string()), Instant::now());
    }
}
