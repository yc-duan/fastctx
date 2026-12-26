//! Fold identities before counting. A reply is always bounded by screen
//! resolution and one page of calls, never by the length of a transcript.

use super::Row;
use super::bands::Trace;
use super::calls::{self, Distribution};
use super::events::WhatCounted;
use super::labels::Labels;
use super::meters::{self, Tail};
use fastctx_types::timeline_usage::{Query, Report};
use std::io;
use std::sync::Arc;

pub(super) struct Snapshot {
    trace: Trace,
    // References share the compact cache rows, not the source bodies.
    calls: Vec<Arc<Row>>,
    distribution: Distribution,
    compactions: Vec<i64>,
    missing: u32,
    last: Option<Arc<Row>>,
    tail: Tail,
}

impl Snapshot {
    pub fn new<'a>(rows: impl Iterator<Item = &'a Arc<Row>>) -> Self {
        let mut rows = rows.collect::<Vec<_>>();
        rows.sort_unstable_by(|a, b| a.place().cmp(&b.place()));
        let (requests, tail) = meters::readings(&rows);
        let trace = Trace::new(requests);
        let mut calls = Vec::new();
        let mut compactions = Vec::new();
        let mut missing = 0;
        let mut distribution = Distribution::default();
        for row in &rows {
            match &row.fact.kind {
                WhatCounted::Missing => missing += 1,
                WhatCounted::Compaction => compactions.push(row.fact.at),
                WhatCounted::Tool(tool) => {
                    calls.push(Arc::clone(row));
                    distribution.add(tool);
                }
                WhatCounted::Request(_) => {}
            }
        }
        // Timeline order resolves equal times. Host clocks can move back.
        calls.sort_by_key(|r| r.fact.at);
        compactions.sort_unstable();
        Self { trace, calls, distribution, compactions, missing, last: rows.last().map(|r| Arc::clone(r)), tail }
    }

    pub fn overhead(&self) -> usize {
        self.trace.extra() + self.distribution.footprint() + self.tail.footprint()
    }

    /// A normal growing turn keeps the index already built. Corrections,
    /// ambiguous accounting identities or late reports take the full fold.
    pub(super) fn appended(&mut self, row: &Arc<Row>) -> bool {
        if self.last.as_ref().is_some_and(|last| last.place() >= row.place()) {
            return false;
        }
        let at = row.fact.at;
        match &row.fact.kind {
            WhatCounted::Missing => self.missing += 1,
            WhatCounted::Compaction if self.compactions.last().is_none_or(|&last| last <= at) => {
                self.compactions.push(at)
            }
            WhatCounted::Tool(tool) if self.calls.last().is_none_or(|r| r.fact.at <= at) => {
                self.calls.push(row.clone());
                self.distribution.add(tool);
            }
            WhatCounted::Request(request) if self.trace.points.last().is_none_or(|p| p.at <= at) => {
                if !self.tail.append(request, at, &mut self.trace) {
                    return false;
                }
            }
            _ => return false,
        }
        self.last = Some(row.clone());
        true
    }

    pub fn report(&self, query: &Query, labels: &mut Labels) -> io::Result<Report> {
        let points = &self.trace.points;
        let total = points.len();
        let [start, end] = query
            .range
            .map(|[a, b]| [a as usize, (b as usize).min(total)])
            .filter(|[a, b]| a < b)
            .unwrap_or([0, total]);
        let selected = &points[start..end];
        // Align tool and compaction markers by completion time. They
        // are not estimates of which request paid for which tool.
        let first = if start == 0 { i64::MIN } else { points[start - 1].at };
        let last = if end == total { i64::MAX } else { points[end - 1].at };
        let calls = &self.calls
            [self.calls.partition_point(|r| r.fact.at <= first)..self.calls.partition_point(|r| r.fact.at <= last)];
        let compact = &self.compactions
            [self.compactions.partition_point(|&t| t <= first)..self.compactions.partition_point(|&t| t <= last)];
        let mut result = Report {
            requests: total as u32,
            range: [start as u32, end as u32],
            missing: self.missing,
            at: selected.first().zip(selected.last()).map(|(a, b)| [a.at, b.at]),
            latest: points.last().filter(|p| !p.aggregate).map(|p| p.tokens),
            latest_at: points.last().map(|p| p.at),
            compactions: compact.len() as u32,
            tools: calls.len() as u32,
            ..Report::default()
        };
        self.trace.draw(start, end, compact, &mut result);
        let whole = (calls.len() == self.calls.len()).then_some(&self.distribution);
        calls::page(calls, whole, query, &mut result, labels)?;
        Ok(result)
    }
}
