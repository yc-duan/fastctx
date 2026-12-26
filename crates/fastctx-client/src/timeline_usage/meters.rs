//! Three kinds of evidence share the same timeline: host request reports,
//! transcript blocks and turn totals. Match identities before choosing a
//! source, and never add a turn total on top of the same turn's requests.

use super::Row;
pub(super) use super::codex::Tail;
use super::events::{Origin, WhatCounted};
use fastctx_types::timeline_usage::Tokens;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy)]
pub(super) struct Point {
    pub at: i64,
    pub order: u32,
    pub tokens: Tokens,
    pub aggregate: bool,
}

#[derive(Default)]
struct Turn {
    observed: Vec<Point>,
    steps: Vec<Point>,
    total: Option<Point>,
}

fn sum(points: &[Point]) -> Tokens {
    let mut sum = Tokens::default();
    for p in points {
        sum.add(p.tokens);
    }
    sum
}

fn contains(whole: Tokens, part: Tokens) -> bool {
    whole.fresh >= part.fresh && whole.read >= part.read && whole.write >= part.write && whole.output >= part.output
}

impl Turn {
    fn finish(self, output: &mut Vec<Point>) {
        let Self { observed, steps, total } = self;
        let observed_sum = sum(&observed);
        let step_sum = sum(&steps);
        if let Some(total) = total {
            if !observed.is_empty() && observed_sum == total.tokens {
                output.extend(observed);
            } else if !steps.is_empty() && step_sum == total.tokens {
                output.extend(steps);
            } else if contains(total.tokens, observed_sum) && contains(total.tokens, step_sum) {
                // A partial transcript does not define how the missing
                // usage was split. Keep one real reading instead.
                output.push(total);
            } else {
                // A partial end report must not discard the fuller source.
                output.extend(if steps.is_empty() || contains(observed_sum, step_sum) { observed } else { steps });
            }
        } else if steps.is_empty() || contains(observed_sum, step_sum) {
            output.extend(observed);
        } else {
            output.extend(steps);
        }
    }
}

pub(super) fn readings(rows: &[&Arc<Row>]) -> (Vec<Point>, Tail) {
    // Transcript chunks can arrive after the turn ended, without a turn
    // key. Keep a known turn association when the final chunk lacks one.
    let mut blocks = HashMap::new();
    let mut steps = HashMap::new();
    for row in rows {
        let WhatCounted::Request(request) = &row.fact.kind else { continue };
        let turn = request.turn.as_deref();
        match &request.origin {
            Origin::Claude(Some(id)) => {
                let latest = blocks.entry(id.as_ref()).or_insert((row.item(), turn));
                *latest = (row.item(), turn.or(latest.1));
            }
            Origin::Step(step) => {
                steps.insert((turn, *step), row.item());
            }
            _ => {}
        }
    }

    let mut turns = HashMap::<&str, Turn>::new();
    let mut output = Vec::new();
    let mut tail = Tail::default();
    let mut closed = None;
    for (order, row) in rows.iter().enumerate() {
        let WhatCounted::Request(request) = &row.fact.kind else { continue };
        tail.observe(request);
        let mut point = Point {
            order: order as u32,
            at: row.fact.at,
            tokens: request.tokens,
            aggregate: matches!(request.origin, Origin::Turn | Origin::Fallback { .. }),
        };
        let mut turn = request.turn.as_deref();
        match &request.origin {
            Origin::Codex(counter) => {
                if !counter.advance(&mut tail.previous, &mut point) {
                    continue;
                }
                tail.counted(point);
            }
            Origin::Claude(id) => {
                if let Some(id) = id {
                    let &(last, known) = blocks.get(id.as_ref()).expect("a recorded block");
                    if last != row.item() {
                        continue;
                    }
                    turn = known;
                }
                // An unplaced assistant block can trail its turn in the
                // official transcript. Attach only to the adjacent known
                // total when that block fits the unaccounted remainder.
                if turn.is_none()
                    && let Some(key) = closed
                    && let Some(facts) = turns.get(key)
                    && let Some(total) = facts.total
                {
                    let mut included = sum(&facts.observed);
                    included.add(point.tokens);
                    if contains(total.tokens, included) {
                        turn = Some(key);
                    }
                }
            }
            Origin::Step(step) => {
                if steps.get(&(turn, *step)).copied() != Some(row.item()) {
                    continue;
                }
            }
            Origin::Fallback { claude } => {
                if let Some(key) = turn {
                    turns.entry(key).or_default().total = Some(point);
                    closed = claude.then_some(key);
                }
                continue;
            }
            Origin::Turn => {}
        }
        if closed != turn {
            closed = None;
        }
        if let Some(key) = turn {
            let data = turns.entry(key).or_default();
            if matches!(request.origin, Origin::Step(_)) {
                data.steps.push(point);
            } else {
                data.observed.push(point);
            }
        } else {
            output.push(point);
        }
    }
    // A hash table must not break ties: hosts often timestamp several
    // reports in the same millisecond.
    for turn in turns.into_values() {
        turn.finish(&mut output);
    }
    output.sort_unstable_by_key(|point| (point.at, point.order));
    (output, tail)
}
