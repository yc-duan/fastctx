//! A Codex notification can also be a retry, an unchanged quota update,
//! or a context estimate after compaction. Prefer consistent component
//! deltas to a stale last request, never the cumulative total itself.

use super::events::{Origin, Request};
use super::meters::Point;
use fastctx_types::timeline_usage::Tokens;
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub(super) struct Counter {
    count: u64,
    total: Option<Tokens>,
}

impl Counter {
    pub fn read(total: &Value, count: u64) -> Self {
        let full = || {
            let input = total["inputTokens"].as_u64()?;
            let output = total["outputTokens"].as_u64()?;
            if input.checked_add(output)? != count {
                return None;
            }
            let read = total["cachedInputTokens"].as_u64()?;
            let write = total["cacheWriteInputTokens"].as_u64().unwrap_or_default();
            let fresh = input.checked_sub(read)?.checked_sub(write)?;
            Some(Tokens { fresh, read, write, output })
        };
        Self { count, total: full() }
    }

    pub fn complete(self) -> bool {
        self.total.is_some()
    }

    fn difference(self, earlier: Self) -> Option<Tokens> {
        let after = self.total?;
        let before = earlier.total?;
        Some(Tokens {
            fresh: after.fresh.checked_sub(before.fresh)?,
            read: after.read.checked_sub(before.read)?,
            write: after.write.checked_sub(before.write)?,
            output: after.output.checked_sub(before.output)?,
        })
    }

    pub fn advance(self, previous: &mut Option<Self>, point: &mut Point) -> bool {
        if let Some(before) = previous.replace(self) {
            if before.count == self.count {
                return false;
            }
            if let Some(delta) = self.difference(before)
                && delta != point.tokens
            {
                // The public notification may cover more than one response.
                point.tokens = delta;
                point.aggregate = true;
            }
        }
        point.tokens != Tokens::default()
    }
}

/// Append a new Codex request without re-folding completed turns. Never
/// apply this shortcut to late or repeated turns, or transcript blocks.
#[derive(Default)]
pub(super) struct Tail {
    pub previous: Option<Counter>,
    seen: std::collections::HashSet<std::sync::Arc<str>>,
    current: Option<std::sync::Arc<str>>,
    subtotal: Tokens,
    mixed: bool,
}

impl Tail {
    pub fn observe(&mut self, request: &Request) {
        if !matches!(request.origin, Origin::Codex(_) | Origin::Fallback { claude: false }) {
            self.mixed = true;
            return;
        }
        let Some(id) = request.turn.as_ref() else {
            self.current = None;
            return;
        };
        if self.current.as_ref() != Some(id) {
            self.current = self.seen.insert(id.clone()).then(|| id.clone());
            self.subtotal = Tokens::default();
        }
        if matches!(request.origin, Origin::Fallback { .. }) {
            self.current = None;
        }
    }

    pub fn counted(&mut self, point: Point) {
        if self.current.is_some() {
            self.subtotal.add(point.tokens);
        }
    }

    pub fn footprint(&self) -> usize {
        self.seen.capacity() * 20
    }

    pub fn append(&mut self, request: &Request, at: i64, trace: &mut super::bands::Trace) -> bool {
        let Some(turn) = request.turn.as_ref() else { return false };
        if self.mixed {
            return false;
        }
        if matches!(request.origin, Origin::Fallback { claude: false })
            && self.current.as_ref() == Some(turn)
            && self.subtotal == request.tokens
            && self.subtotal != Tokens::default()
        {
            self.current = None;
            return true;
        }
        let Origin::Codex(counter) = request.origin else {
            return false;
        };
        self.observe(request);
        if self.current.is_none() {
            return false;
        }
        let mut point = Point { at, order: trace.points.len() as u32, tokens: request.tokens, aggregate: false };
        if counter.advance(&mut self.previous, &mut point) {
            self.counted(point);
            trace.push(point);
        }
        true
    }
}
