//! A bounded page of tool calls. Keep the whole-conversation distribution
//! current on append, and materialize labels only for the selected page or
//! a text search. Equal times are ordered by their exact timeline place.

use super::Row;
use super::events::{Tool, WhatCounted};
use super::labels::Labels;
use crate::timeline_copy::{decode_place, hex};
use fastctx_types::session::ToolStatus;
use fastctx_types::timeline_pages::TimelinePlace;
use fastctx_types::timeline_usage::{Anchor, Call, Direction, Measures, Query, Report, ToolGroup, ToolOrder};
use std::collections::HashMap;
use std::io;
use std::sync::Arc;

const GROUPS: usize = 24;
const PAGE: usize = 30;

fn problem(tool: &Tool) -> bool {
    matches!(tool.status, ToolStatus::Failed | ToolStatus::Declined | ToolStatus::Cut)
}

impl Row {
    fn tool(&self) -> &Tool {
        let WhatCounted::Tool(tool) = &self.fact.kind else { unreachable!("not a tool row") };
        tool
    }

    fn call(&self, labels: &mut Labels) -> io::Result<Call> {
        let tool = self.tool();
        let (order, item) = self.place();
        Ok(Call {
            at: self.fact.at,
            name: tool.name.to_string(),
            subject: tool.subject.map(|label| labels.get(label).map(str::to_owned)).transpose()?,
            machine: tool.machine.as_deref().map(str::to_owned),
            duration_ms: tool.duration_ms,
            status: tool.status,
            text_bytes: tool.text_bytes,
            place: TimelinePlace { order: hex(order), item: hex(item) },
        })
    }
}

#[derive(Default)]
struct Tally {
    count: u32,
    problems: u32,
    measures: Measures,
}

impl Tally {
    fn add(&mut self, tool: &Tool) {
        self.count += 1;
        self.problems += u32::from(problem(tool));
        if let Some(time) = tool.duration_ms {
            self.measures.timed += 1;
            self.measures.elapsed_ms = self.measures.elapsed_ms.saturating_add(time);
        }
        if let Some(bytes) = tool.text_bytes {
            self.measures.sized += 1;
            self.measures.text_bytes = self.measures.text_bytes.saturating_add(bytes);
        }
    }

    fn rank(&self, order: ToolOrder) -> Option<u64> {
        let m = self.measures;
        match order {
            ToolOrder::Duration => (m.timed > 0).then_some(m.elapsed_ms),
            ToolOrder::Output => (m.sized > 0).then_some(m.text_bytes),
            ToolOrder::Problems => Some(self.problems.into()),
            ToolOrder::Recent => Some(self.count.into()),
        }
    }
}

#[derive(Default)]
pub(super) struct Distribution {
    total: Tally,
    groups: HashMap<Arc<str>, Tally>,
}

impl Distribution {
    pub fn add(&mut self, tool: &Tool) {
        self.total.add(tool);
        self.groups.entry(tool.name.clone()).or_default().add(tool);
    }

    pub fn footprint(&self) -> usize {
        self.groups.capacity() * (size_of::<Tally>() + 24)
    }

    fn show(&self, query: &Query, report: &mut Report) {
        report.filtered = self.total.count;
        report.problems = self.total.problems;
        report.measures = self.total.measures;
        let mut groups = self.groups.iter().collect::<Vec<_>>();
        let cmp = |(a, x): &(&Arc<str>, &Tally), (b, y): &(&Arc<str>, &Tally)| {
            y.rank(query.order).cmp(&x.rank(query.order)).then_with(|| y.count.cmp(&x.count)).then_with(|| a.cmp(b))
        };
        if groups.len() > GROUPS {
            groups.select_nth_unstable_by(GROUPS, cmp);
            groups.truncate(GROUPS);
        }
        groups.sort_unstable_by(cmp);
        if let Some(picked) = query.tool.as_deref()
            && !groups.iter().any(|(name, _)| name.as_ref() == picked)
            && let Some(found) = self.groups.get_key_value(picked)
            && let Some(last) = groups.last_mut()
        {
            *last = found;
        }
        report.groups = groups
            .into_iter()
            .map(|(name, group)| ToolGroup {
                name: name.to_string(),
                count: group.count,
                problems: group.problems,
                measures: group.measures,
            })
            .collect();
    }
}

fn page_bounds(
    query: &Query,
    report: &mut Report,
    len: usize,
    rank: impl FnOnce(&Anchor, (&[u8], &[u8])) -> (usize, bool),
) -> (usize, usize) {
    report.matching = len as u32;
    let mut start = (query.offset as usize).min(len.saturating_sub(1) / PAGE * PAGE);
    let mut take = PAGE;
    if let Some(anchor) = &query.anchor
        && let Ok(place) = decode_place(anchor.place.clone())
    {
        let (before, equal) = rank(anchor, (&place.order, &place.item));
        match anchor.direction {
            Direction::Before if before > 0 => {
                start = before.saturating_sub(PAGE);
                take = before - start;
            }
            Direction::After if before + usize::from(equal) < len => start = before + usize::from(equal),
            Direction::At if before < len => start = before,
            _ => {}
        }
    }
    report.offset = start as u32;
    (start, take.min(len - start))
}

pub(super) fn page(
    calls: &[Arc<Row>],
    whole: Option<&Distribution>,
    query: &Query,
    report: &mut Report,
    labels: &mut Labels,
) -> io::Result<()> {
    let search = query.search.trim().to_lowercase();
    let indexed = whole.filter(|_| search.is_empty());
    if let Some(all) = indexed
        && query.tool.is_none()
        && query.order == ToolOrder::Recent
    {
        all.show(query, report);
        let (start, take) = page_bounds(query, report, calls.len(), |anchor, place| {
            let key = (anchor.at, place);
            let end = calls.partition_point(|row| (row.fact.at, row.place()) <= key);
            let equal = end != 0 && (calls[end - 1].fact.at, calls[end - 1].place()) == key;
            (calls.len() - end, equal)
        });
        let end = calls.len() - start;
        report.calls = calls[end - take..end].iter().rev().map(|row| row.call(labels)).collect::<io::Result<_>>()?;
        return Ok(());
    }

    let mut groups = Distribution::default();
    let mut matched = Vec::new();
    for row in calls.iter().rev() {
        let tool = row.tool();
        if !search.is_empty()
            && !tool.name.to_lowercase().contains(&search)
            && !tool.machine.as_deref().is_some_and(|m| m.to_lowercase().contains(&search))
        {
            let Some(label) = tool.subject else { continue };
            if !labels.get(label)?.to_lowercase().contains(&search) {
                continue;
            }
        }
        if indexed.is_none() {
            groups.add(tool);
        }
        if query.tool.as_deref().is_some_and(|name| name != tool.name.as_ref())
            || (query.order == ToolOrder::Problems && !problem(tool))
        {
            continue;
        }
        matched.push(row);
    }
    indexed.unwrap_or(&groups).show(query, report);

    let key = |row: &Row| {
        let value = match query.order {
            ToolOrder::Duration => row.tool().duration_ms,
            ToolOrder::Output => row.tool().text_bytes,
            _ => None,
        };
        (value, row.fact.at)
    };
    let cmp = |a: &&Arc<Row>, b: &&Arc<Row>| key(b).cmp(&key(a)).then_with(|| b.place().cmp(&a.place()));
    let (start, take) = page_bounds(query, report, matched.len(), |anchor, target| {
        let boundary = (anchor.value, anchor.at);
        let mut before = 0;
        let mut equal = false;
        for row in &matched {
            match key(row).cmp(&boundary).then_with(|| row.place().cmp(&target)) {
                std::cmp::Ordering::Greater => before += 1,
                std::cmp::Ordering::Equal => equal = true,
                std::cmp::Ordering::Less => {}
            }
        }
        (before, equal)
    });
    if matches!(query.order, ToolOrder::Duration | ToolOrder::Output) {
        if start > 0 {
            matched.select_nth_unstable_by(start, cmp);
        }
        let tail = &mut matched[start..];
        if tail.len() > take {
            tail.select_nth_unstable_by(take, cmp);
        }
        tail[..take].sort_unstable_by(cmp);
    }
    report.calls = matched[start..start + take].iter().map(|row| row.call(labels)).collect::<io::Result<_>>()?;
    Ok(())
}
