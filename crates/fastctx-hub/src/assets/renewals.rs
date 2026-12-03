//! How often a stream is given a new epoch where it would only send again
//! what the hub refused there twice (`Library::refused_again`): once in a
//! while, not each time its device asks. A device that never gives up a
//! refused record asks every few seconds, and each epoch opened for it
//! lengthens the stream's succession for good. Once in a while all the same,
//! and again after the hub starts, so that what the hub would take by then
//! (a hub upgraded to know a newer record, say) still goes.

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long after one such epoch a stream is given the next.
const EVERY: Duration = Duration::from_secs(6 * 3600);

/// The streams remembered at once; with that many, none more is given one.
const KEPT: usize = 4096;

/// When each stream was last given such an epoch.
#[derive(Default)]
pub(crate) struct Renewals {
    given: Mutex<HashMap<String, Instant>>,
}

impl Renewals {
    /// Whether `stream` of `scope` is given one such epoch now: remembered
    /// as given when it is.
    pub(crate) fn lets(&self, scope: &str, stream: &str) -> bool {
        let now = Instant::now();
        let mut given = self.given.lock();
        given.retain(|_, at| now.duration_since(*at) < EVERY);
        let key = format!("{scope}\n{stream}");
        if given.contains_key(&key) || given.len() >= KEPT {
            return false;
        }
        given.insert(key, now);
        true
    }
}
