//! A signed listing can restore a revoked scope only if its previous
//! holding ended before that listing began. Closing is visible to readers
//! immediately, including when the database needs a second attempt.

use super::{Library, Mutex};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Revocations {
    state: Mutex<State>,
    /// Serializes database writes only. Neither a push nor a reader waits
    /// for a disk operation while checking a scope's availability.
    transitions: Mutex<()>,
}

#[derive(Default)]
struct State {
    sequence: u64,
    closing: BTreeMap<String, u64>,
    closed: BTreeMap<String, u64>,
}

impl State {
    fn ready(&self, scope: &str, before: u64) -> bool {
        !self.closing.contains_key(scope) && self.closed.get(scope).is_none_or(|n| *n <= before)
    }
}

impl Revocations {
    pub fn revision(&self) -> u64 {
        self.state.lock().sequence
    }

    pub fn contains(&self, scope: &str) -> bool {
        let state = self.state.lock();
        state.closing.contains_key(scope) || state.closed.contains_key(scope)
    }

    pub fn close(&self, scope: &str) -> u64 {
        let mut state = self.state.lock();
        state.sequence += 1;
        let ticket = state.sequence;
        state.closing.insert(scope.to_owned(), ticket);
        ticket
    }

    pub fn finish(
        &self,
        library: &Library,
        device: &[u8; 32],
        scope: &str,
        ticket: u64,
    ) -> fastctx_content::Result<()> {
        let _transition = self.transitions.lock();
        if self.state.lock().closing.get(scope) != Some(&ticket) {
            return Ok(());
        }
        library.revoke_keeping(scope, device)?;
        let mut state = self.state.lock();
        if state.closing.get(scope) == Some(&ticket) {
            state.closing.remove(scope);
            state.sequence += 1;
            let at = state.sequence;
            state.closed.insert(scope.to_owned(), at);
        }
        Ok(())
    }

    /// Finish any interrupted writes before issuing a new request. Each
    /// retry checks its ticket so it cannot undo a later reauthorization.
    pub fn before_listing(&self, library: &Library, device: &[u8; 32]) -> fastctx_content::Result<u64> {
        let pending = self.state.lock().closing.clone();
        for (scope, ticket) in pending {
            self.finish(library, device, &scope, ticket)?;
        }
        Ok(self.state.lock().sequence)
    }

    pub fn install(
        &self,
        scope: &str,
        before: u64,
        write: impl FnOnce() -> fastctx_content::Result<()>,
    ) -> fastctx_content::Result<bool> {
        let _transition = self.transitions.lock();
        if !self.state.lock().ready(scope, before) {
            return Ok(false);
        }
        write()?;
        let mut state = self.state.lock();
        if !state.ready(scope, before) {
            return Ok(false);
        }
        state.closed.remove(scope);
        Ok(true)
    }
}
