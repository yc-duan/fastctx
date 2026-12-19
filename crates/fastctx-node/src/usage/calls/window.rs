//! Merge indexed requests with the process balances in reverse order.
//! Numbered pages count all matches. A cursor page stops after its lookahead.
//! Neither path materializes a vector of the month's matching requests.

use super::{Call, Day, Found, UsageCallsQuery, UsageCallsSum, key};
use fastctx_types::usage::Usd;
use jiff::Timestamp;

pub(super) type Hit = (Timestamp, [u8; 32], Found);

impl Day {
    /// Keep file offsets in append order. Only the suffix which may contain
    /// new rows needs sorting; late receipts can belong before its old tail.
    pub(super) fn arrange(&mut self) {
        let held = self.order.len();
        let Some(first) = self.calls[held..].iter().map(|call| call.at).min() else { return };
        let start = self.order.partition_point(|&id| self.calls[id].at < first);
        self.order.extend(held..self.calls.len());
        let changed = &mut self.order[start..];
        changed.sort_unstable_by_key(|&id| {
            let call = &self.calls[id];
            (call.at, call.key, call.line, call.item)
        });
        // Two indistinguishable rows can occur in older ledgers without
        // request ids. Keep both reachable when a page ends between them.
        let mut prior = None;
        let mut repeated = false;
        for &id in changed.iter() {
            let call = &mut self.calls[id];
            let original = (call.at, call.key);
            if Some(original) == prior {
                call.key = key(&call.key, id);
                repeated = true;
            }
            prior = Some(original);
        }
        if repeated {
            changed.sort_unstable_by_key(|&id| (self.calls[id].at, self.calls[id].key));
        }
    }

    pub(super) fn entries(&self, query: &UsageCallsQuery) -> impl Iterator<Item = &Call> {
        let end = self.order.partition_point(|&id| {
            let at = self.calls[id].at;
            query.before.as_ref().is_none_or(|cursor| at <= cursor.at) && query.until.is_none_or(|until| at < until)
        });
        self.order[..end].iter().rev().map(|&id| &self.calls[id])
    }
}

pub(super) struct Page {
    start: usize,
    size: usize,
    numbered: bool,
    pub(super) total: usize,
    pub(super) sum: UsageCallsSum,
    pub(super) rows: Vec<Hit>,
}

impl Page {
    pub(super) fn new(query: &UsageCallsQuery) -> Self {
        let size = query.page_size();
        Self {
            start: (query.page.unwrap_or_default() as usize).saturating_mul(size),
            size,
            numbered: query.page.is_some(),
            total: 0,
            sum: UsageCallsSum::default(),
            rows: Vec::with_capacity(size),
        }
    }

    pub(super) fn more(&self) -> bool {
        self.total > self.start.saturating_add(self.size)
    }

    pub(super) fn full(&self) -> bool {
        !self.numbered && self.more()
    }

    fn push(&mut self, hit: Hit) {
        if self.total >= self.start && self.rows.len() < self.size {
            self.rows.push(hit);
        }
        self.total += 1;
    }

    pub(super) fn before(&mut self, balances: &mut Vec<Hit>, call: &Call) {
        while !self.full() && balances.last().is_some_and(|(at, key, _)| (*at, *key) > (call.at, call.key)) {
            self.push(balances.pop().expect("the newest balance"));
        }
    }

    pub(super) fn rest(&mut self, balances: Vec<Hit>) {
        for hit in balances.into_iter().rev() {
            if self.full() {
                break;
            }
            self.push(hit);
        }
    }

    pub(super) fn record(&mut self, call: &Call, file: usize) {
        if self.numbered {
            if call.credits {
                self.sum.credits = Some(self.sum.credits.unwrap_or_default().saturating_add(Usd(call.usd)));
            }
            super::tally(
                &mut self.sum,
                call.usd,
                call.fable && !call.credits,
                call.observed.then_some((call.input, call.output)),
            );
        }
        self.push((call.at, call.key, Found::Kept { file, line: call.line, item: call.item }));
    }
}

/// Process balances are not immutable ledger rows. Give coincident equal
/// balances separate cursors while keeping the original key of the first.
pub(super) fn sort(balances: &mut [Hit]) {
    balances.sort_unstable_by_key(|(at, key, _)| (*at, *key));
    let mut prior = None;
    let mut count = 0;
    for (at, id, _) in balances.iter_mut() {
        let original = (*at, *id);
        if Some(original) == prior {
            count += 1;
            *id = key(id, count);
        } else {
            count = 0;
        }
        prior = Some(original);
    }
    if balances.len() > 1 {
        balances.sort_unstable_by_key(|(at, key, _)| (*at, *key));
    }
}
