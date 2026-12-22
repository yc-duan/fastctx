//! A login's use as one reader may see it: everyone's to an account that may
//! work on this machine, its own alone to an account the login assists,
//! which does not see the login's account's windows either.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use fastctx_types::access::HubAccount;
use fastctx_types::usage::{
    KindsUsd, ModelUse, Tokens, UsageCounted, UsageHour, UsagePerson, UsageReading, UsageReport, UsageShare, UsageSpan,
    UsageSum, UsageWeek, Usd, WeekUse,
};
use jiff::{SignedDuration, Timestamp};

use super::ledger::{Reading, Use};
use super::reckoning::Reckoned;
use super::{Entry, WEEK_SECONDS, Week};
use crate::Node;

/// The same at OpenAI's list prices for its GPT-5 models, which share out
/// a week's window among those who used a Codex login, which keeps no
/// cost: a cached input token a tenth of an uncached one, output, its
/// reasoning among it, eight times.
const CODEX_READ: f64 = 0.1;
const CODEX_OUTPUT: f64 = 8.0;

/// Resets this close are one: Codex says a window's reset a few seconds
/// apart from one reading to the next.
const SAME_RESET: SignedDuration = SignedDuration::from_secs(120);

/// Who reads a login's report, and so what of it they are told.
#[derive(Clone)]
pub(crate) struct Reader {
    /// Their own use alone, where they may not see everyone's.
    pub only: Option<HubAccount>,
    /// They manage the login with its owner: besides all of their own, what
    /// each other person used of the week, without its hours or what it went
    /// to (用户 2026-11-19), and the login's windows.
    pub managing: bool,
    /// They may work on the machine: the vendor's resets are theirs to see.
    pub owner: bool,
    /// They may reset the week's usage: the resets made are theirs to see.
    pub may_reset: bool,
}

impl Reader {
    /// The machine's own user.
    pub(crate) const WHOLE: Reader = Reader { only: None, managing: false, owner: true, may_reset: true };
}

/// `agent`'s login `dir` here, as `reader` may see it.
pub(crate) fn report(node: &Node, agent: &str, dir: &Path, reader: &Reader, lean: bool) -> io::Result<UsageReport> {
    let ledger = super::ledger(node, agent, dir);
    super::with_book(node, &ledger, |book| {
        let report = made(agent, &ledger, book, reader, true, lean)?;
        // Read whole for one who sees it whole, it is held against what the
        // login's record tells of the week (`told_checks`).
        if agent == "claude" && reader.only.is_none() {
            let now = Timestamp::now();
            let reckoned = super::reckoning::of(&ledger, book, agent, now);
            if let Err(error) = super::told_checks::note(&ledger, book, &reckoned, &report, now) {
                node.log.line(format_args!("counting what {} told of its week: {error}", ledger.display()));
            }
        }
        Ok(report)
    })
}

/// `agent`'s ledger at `ledger`, read whole now and kept nowhere: one put
/// back together from copies (`super::copied`), everyone's use in it, or
/// `only`'s alone.
pub(super) fn report_of(agent: &str, ledger: &Path, only: Option<&HubAccount>, owner: bool) -> io::Result<UsageReport> {
    let mut book = super::ledger::Book::default();
    book.load_at(ledger, Timestamp::now())?;
    // What a week is reckoned to hold is kept beside the ledger it is of,
    // not among its copies.
    let reader = Reader { only: only.cloned(), managing: false, owner, may_reset: false };
    made(agent, ledger, &mut book, &reader, false, false)
}

/// The report of the ledger at `ledger`, loaded as `book`; with what the
/// login's week is reckoned to hold where `reckon` and it is metered.
fn made(
    agent: &str,
    ledger: &Path,
    book: &mut super::ledger::Book,
    reader: &Reader,
    reckon: bool,
    lean: bool,
) -> io::Result<UsageReport> {
    let (only, owner) = (reader.only.as_ref(), reader.owner);
    let now = Timestamp::now();
    let oldest = now - SignedDuration::from_hours(24 * super::KEPT_DAYS);
    let since = Timestamp::from_second(oldest.as_second().div_euclid(86400) * 86400).expect("retained day");
    let history = book.reset_history();
    let reckoned = (reckon && (agent == "claude" || book.subscription.is_some()))
        .then(|| super::reckoning::of(ledger, book, agent, now));
    let cut = reckoned.as_ref().map(Reckoned::edges).unwrap_or_default();
    // The chart gets its week sums from the reckoning. Do not construct
    // another year's per-person shares or clone the readings just to clear them.
    let cuts = super::history::Cuts { extra: &cut, with_windows: !(lean && reckoned.is_some()) };
    let mut rows = book.history.gather(ledger, since, now, book.reading.as_ref(), &history, cuts)?;
    rows.entries.extend(book.balances().into_iter().filter(|row| row.at() >= since));
    let resets = (owner && only.is_none()).then(|| {
        let mut resets: Vec<_> = history.iter().map(|(_, reset)| reset.clone()).collect();
        resets.sort_by_key(|reset| std::cmp::Reverse(reset.confirmed_at));
        resets
    });
    let managing = reader.managing && only.is_some();
    let mut report = summarize(agent, only, now, book.reading.as_ref(), &rows, &history, reckoned.as_ref())?;
    if managing {
        let whole = summarize(agent, None, now, book.reading.as_ref(), &rows, &history, reckoned.as_ref())?;
        managed(&mut report, whole, only);
    }
    report.resets = resets;
    report.reckoning = reckoned.map(|reckoned| reckoned.told(only.is_none() || managing, reader.may_reset));
    Ok(report)
}

/// `own`, the report of one who manages the login with its owner, with what
/// they see of everyone else's: the login's windows, what the account used
/// of each week, and what each other person used of this one, as sums.
fn managed(own: &mut UsageReport, whole: UsageReport, only: Option<&HubAccount>) {
    own.readings = whole.readings;
    // The weeks are the same in both: they are cut from the readings alone.
    for (span, of) in own.weeks.iter_mut().zip(&whole.weeks) {
        if span.start == of.start {
            span.used_tenths = of.used_tenths;
        }
    }
    // Those who used it this week, as quota dollars: not their tokens, nor
    // anyone who used it before and not now.
    let others = whole.people.into_iter().filter(|person| {
        person.account.as_ref() != only && person.week.tokens + person.week.usd.unwrap_or_default().0 > 0
    });
    let sum = |sum: UsageSum| UsageSum {
        tokens: 0,
        usd: sum.usd.map(|usd| usd.saturating_sub(sum.credits.unwrap_or_default())),
        credits: None,
    };
    own.people.extend(others.map(|person| UsagePerson {
        week: sum(person.week),
        fable: person.fable.map(sum),
        day: None,
        went: None,
        ..person
    }));
}

pub(super) fn summarize(
    agent: &str,
    only: Option<&HubAccount>,
    now: Timestamp,
    reading: Option<&Reading>,
    rows: &super::history::Rows,
    resets: &[(Option<String>, fastctx_types::usage::UsageReset)],
    reckoned: Option<&Reckoned>,
) -> io::Result<UsageReport> {
    let entries = &rows.entries;
    let day = now - SignedDuration::from_hours(24);
    let week = super::readings::week(reading, now);
    let in_week = |at: Timestamp| at >= week.start && at < week.end.max(now);
    let owners: Vec<_> = entries
        .iter()
        .filter_map(|row| match row {
            Entry::Account { at, account, .. } => Some((*at, account.clone())),
            _ => None,
        })
        .collect();
    let current_owner = owners.iter().max_by_key(|(at, _)| *at).map(|(_, key)| key.clone());
    let owner_of = |row: &Entry| match row {
        Entry::Reading { at, account, .. } => account.clone().or_else(|| {
            owners
                .iter()
                .filter(|(since, _)| since <= at)
                .max_by_key(|(since, _)| *since)
                .or_else(|| owners.iter().min_by_key(|(since, _)| *since))
                .map(|(_, key)| key.clone())
        }),
        _ => None,
    };
    let spans: &[Span] = if rows.with_windows { &rows.spans } else { &[] };
    let span_of = |at: Timestamp| {
        let index = spans.partition_point(|span| span.start <= at).checked_sub(1)?;
        (at < spans[index].end).then_some(index)
    };
    // What the account used of each week's window, to share out among
    // those who used it; an account the login only assists is told none.
    let mut reached: Vec<Option<u32>> = vec![None; spans.len()];
    let mut weights: BTreeMap<(usize, u32), f64> = BTreeMap::new();
    let mut people: Vec<Option<HubAccount>> = entries
        .iter()
        .flat_map(Entry::uses)
        .map(|(who, _)| who)
        .filter(|who| only.is_none_or(|only| who.as_ref() == Some(only)))
        .collect();
    people.sort_by_key(|who| who.as_ref().map(|who| (who.hub.to_string(), who.account.to_string())));
    people.dedup();
    let person = |who: &Option<HubAccount>| people.iter().position(|known| known == who).expect("known person") as u32;
    let mut hours: BTreeMap<(Timestamp, u32), UsageSum> = BTreeMap::new();
    let mut fable_hours: BTreeMap<(Timestamp, u32), Usd> = BTreeMap::new();
    let mut used: BTreeMap<(usize, u32), UsageSum> = BTreeMap::new();
    let mut weekly: BTreeMap<u32, UsageSum> = BTreeMap::new();
    let mut fable: BTreeMap<u32, UsageSum> = BTreeMap::new();
    let mut daily: BTreeMap<u32, UsageSum> = BTreeMap::new();
    let mut counted: BTreeMap<u32, UsageCounted> = BTreeMap::new();
    let mut went: BTreeMap<u32, Tally> = BTreeMap::new();
    let mut all = Tally::default();
    let mut readings = Vec::new();
    for entry in entries {
        let at = entry.at();
        if let Entry::Reading { windows, .. } = entry {
            if only.is_some() {
                continue;
            }
            // Until confirmation, stored snapshots still carried the previous
            // maximum. They are not observations of the newly established week.
            let windows: Vec<_> = windows
                .iter()
                .filter(|window| {
                    !resets.iter().any(|(account, reset)| {
                        *account == owner_of(entry)
                            && reset.window == window.name
                            && at >= reset.since
                            && at < reset.confirmed_at
                            && window.resets_at.is_some_and(|end| same(end, reset.resets_at))
                    })
                })
                .cloned()
                .collect();
            if let Some(span) = span_of(at)
                && owner_of(entry) == spans[span].account
                && let Some(window) = windows.iter().find(|window| {
                    window.minutes == Some(10_080)
                        && window.resets_at.is_some_and(|reset| same(reset, spans[span].reset))
                })
            {
                reached[span] = Some(reached[span].unwrap_or(0).max(window.used_tenths));
            }
            if in_week(at) && owner_of(entry) == current_owner {
                readings.push(UsageReading { at, windows: windows.clone() });
            }
            continue;
        }
        for (who, usage) in entry.uses() {
            if only.is_some_and(|only| who.as_ref() != Some(only)) {
                continue;
            }
            let index = person(&who);
            let count = usage.tokens.total();
            let hour = if matches!(entry, Entry::Summary { .. }) { at } else { bucket(at, &rows.boundaries) };
            let bucket = hours.entry((hour, index)).or_default();
            bucket.add(count, usage.usd);
            if usage.credits() {
                bucket.add_credits(usage.usd.unwrap_or_default());
            }
            let on_fable = agent == "claude"
                && !usage.credits()
                && fastctx_hosts::claude::pricing::is_fable(&usage.model)
                && usage.call.as_ref().is_none_or(|call| call.observed);
            if on_fable {
                let spent = fable_hours.entry((hour, index)).or_insert(Usd::ZERO);
                *spent = spent.saturating_add(usage.usd.unwrap_or(Usd::ZERO));
            }
            if let Some(span) = span_of(at) {
                let amount = if usage.credits() { Some(Usd::ZERO) } else { usage.usd };
                used.entry((span, index)).or_default().add(count, amount);
                // Do not sum legacy token weights and quota dollars in one period.
                if agent != "codex" || reckoned.is_none() || amount.is_some() {
                    *weights.entry((span, index)).or_default() += weight(agent, Some(&usage.tokens), amount);
                }
            }
            if at >= day {
                daily.entry(index).or_default().add(count, usage.usd);
            }
            if in_week(at) {
                let total = weekly.entry(index).or_default();
                total.add(count, usage.usd);
                if usage.credits() {
                    total.add_credits(usage.usd.unwrap_or_default());
                }
                if on_fable {
                    fable.entry(index).or_default().add(count, usage.usd);
                }
                // In quota dollars, as it counts after the resets made by hand.
                if !usage.credits()
                    && let (Some(reckoned), Some(usd)) = (reckoned, usage.usd)
                {
                    let quota = if on_fable { super::reckoning::quota_of_fable(usd) } else { usd };
                    let quota = reckoned.counted(at, quota);
                    let counted = counted.entry(index).or_default();
                    counted.week = counted.week.saturating_add(quota);
                    if on_fable {
                        counted.fable = counted.fable.saturating_add(quota);
                    }
                }
                went.entry(index).or_default().add(&usage);
                all.add(&usage);
            }
        }
    }
    Ok(UsageReport {
        history: None,
        people: people
            .into_iter()
            .enumerate()
            .map(|(index, account)| {
                let index = index as u32;
                UsagePerson {
                    account,
                    week: weekly.get(&index).copied().unwrap_or_default(),
                    day: Some(daily.get(&index).copied().unwrap_or_default()),
                    fable: (agent == "claude").then(|| fable.get(&index).copied().unwrap_or_default()),
                    went: Some(went.remove(&index).unwrap_or_default().went()),
                    counted: reckoned.map(|_| counted.get(&index).copied().unwrap_or_default()),
                }
            })
            .collect(),
        hours: hours
            .into_iter()
            .map(|((at, person), sum)| UsageHour {
                at,
                person,
                sum,
                fable: (agent == "claude").then(|| fable_hours.get(&(at, person)).copied().unwrap_or(Usd::ZERO)),
            })
            .collect(),
        week: UsageWeek { start: Some(week.start), end: Some(week.end), window: week.window, went: all.went() },
        readings,
        resets: None,
        reckoning: None,
        weeks: spans
            .iter()
            .enumerate()
            .map(|(index, span)| {
                let all: f64 = weights.range((index, 0)..=(index, u32::MAX)).map(|(_, weight)| weight).sum();
                let part = |person: u32| {
                    let reached = reached[index]?;
                    let weight = weights.get(&(index, person)).copied().unwrap_or(0.0);
                    Some(if all > 0.0 { (f64::from(reached) * weight / all).round() as u32 } else { 0 })
                };
                UsageSpan {
                    start: span.start,
                    end: span.end,
                    used_tenths: reached[index],
                    used: used
                        .range((index, 0)..=(index, u32::MAX))
                        .map(|((_, person), sum)| UsageShare {
                            person: *person,
                            sum: *sum,
                            quota_tenths: part(*person),
                        })
                        .collect(),
                }
            })
            .collect(),
    })
}

/// One week of the login's own window: when it began and ended, and the
/// reset its readings named.
pub(super) struct Span {
    pub start: Timestamp,
    pub end: Timestamp,
    pub reset: Timestamp,
    pub account: Option<String>,
}

fn same(a: Timestamp, b: Timestamp) -> bool {
    a.duration_since(b).abs() <= SAME_RESET
}

/// What one ledger entry weighs in sharing out a week's window: Claude
/// Code's dollars; Codex's tokens at list-price weights.
fn weight(agent: &str, tokens: Option<&Tokens>, usd: Option<Usd>) -> f64 {
    if agent == "claude" || usd.is_some() {
        return usd.map_or(0.0, |usd| usd.0 as f64);
    }
    tokens.map_or(0.0, |tokens| {
        tokens.input as f64
            + tokens.cache_read as f64 * CODEX_READ
            + (tokens.output + tokens.reasoning) as f64 * CODEX_OUTPUT
    })
}

/// The login's weeks over the year, oldest first, the current one last: a
/// week back from each reset of its seven-day window a reading had, each
/// ended where the next began if that was sooner, as when another account
/// logged in. Only weeks a reading recorded: none before the first.
pub(super) fn spans<'a>(
    entries: impl Iterator<Item = &'a Entry> + Clone,
    current: Week,
    resets: &[(Option<String>, fastctx_types::usage::UsageReset)],
) -> Vec<Span> {
    if !current.window {
        return Vec::new();
    }
    let mut owners: Vec<_> = entries
        .clone()
        .filter_map(|row| match row {
            Entry::Account { at, account, .. } => Some((*at, account.clone())),
            _ => None,
        })
        .collect();
    owners.sort_by_key(|(at, _)| *at);
    let mut periods: Vec<(Timestamp, Option<String>, Timestamp)> = entries
        .filter_map(|entry| match entry {
            Entry::Reading { at, windows, account, .. } => {
                let reset = super::readings::window(windows, 10_080, *at)?.resets_at?;
                let account = account.clone().or_else(|| {
                    owners
                        .iter()
                        .rev()
                        .find(|(since, _)| since <= at)
                        .or_else(|| owners.first())
                        .map(|(_, key)| key.clone())
                });
                Some((reset, account, *at))
            }
            _ => None,
        })
        .filter(|(reset, _, _)| *reset < current.end && !same(*reset, current.end))
        .collect();
    periods.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    periods.dedup_by(|later, earlier| later.1 == earlier.1 && same(later.0, earlier.0));
    periods.sort_by_key(|(reset, _, seen)| (*reset, *seen));
    let week = SignedDuration::from_secs(WEEK_SECONDS);
    let mut spans: Vec<Span> = periods
        .into_iter()
        .map(|(reset, account, _)| Span { start: reset - week, end: reset, reset, account })
        .collect();
    spans.push(Span {
        start: current.end - week,
        end: current.end,
        reset: current.end,
        account: owners.last().map(|(_, key)| key.clone()),
    });
    for index in 1..spans.len() {
        let next = spans[index].start;
        if spans[index - 1].end > next {
            spans[index - 1].end = next;
        }
    }
    spans.retain(|span| span.start < span.end);
    spans
        .into_iter()
        .flat_map(|span| {
            let mut cuts: Vec<_> = resets
                .iter()
                .filter(|(account, reset)| {
                    *account == span.account
                        && same(reset.resets_at, span.reset)
                        && reset.since > span.start
                        && reset.since < span.end
                })
                .map(|(_, reset)| reset.since)
                .collect();
            if same(span.reset, current.end) && current.start > span.start && current.start < span.end {
                cuts.push(current.start);
            }
            cuts.extend([span.start, span.end]);
            cuts.sort();
            cuts.dedup();
            cuts.windows(2)
                .map(|cut| Span { start: cut[0], end: cut[1], reset: span.reset, account: span.account.clone() })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// What a week's committed per-model uses went to.
#[derive(Default)]
struct Tally {
    models: BTreeMap<String, UsageSum>,
    tokens: Tokens,
    kinds: Option<KindsUsd>,
    legacy: BTreeMap<String, (Tokens, Option<Usd>)>,
}
impl Tally {
    fn add(&mut self, usage: &Use) {
        self.models.entry(usage.model.clone()).or_default().add(usage.tokens.total(), usage.usd);
        self.tokens.add(&usage.tokens);
        if let Some(kinds) = usage.kinds {
            super::claude::add_kinds(self.kinds.get_or_insert_with(Default::default), kinds);
        } else {
            // Old rows kept costs and turn tokens separately. Pair only those
            // legacy quantities by model, without reclassifying modern requests.
            let (tokens, usd) = self.legacy.entry(usage.model.clone()).or_default();
            tokens.add(&usage.tokens);
            if let Some(amount) = usage.usd {
                *usd = Some(usd.unwrap_or_default().saturating_add(amount));
            }
        }
    }
    fn went(mut self) -> WeekUse {
        for (model, (tokens, usd)) in &self.legacy {
            if let Some(usd) = usd {
                super::claude::add_kinds(
                    self.kinds.get_or_insert_with(Default::default),
                    super::claude::kinds(model, tokens, *usd),
                );
            }
        }
        let mut models: Vec<ModelUse> = self.models.into_iter().map(|(model, sum)| ModelUse { model, sum }).collect();
        models.sort_by(|a, b| {
            b.sum.usd.cmp(&a.sum.usd).then(b.sum.tokens.cmp(&a.sum.tokens)).then(a.model.cmp(&b.model))
        });
        WeekUse { models, tokens: self.tokens, kinds_usd: self.kinds }
    }
}

pub(super) fn boundaries(spans: &[Span], week: Week) -> Vec<Timestamp> {
    let mut cuts: Vec<_> = spans.iter().flat_map(|span| [span.start, span.end]).collect();
    if week.window {
        cuts.extend([week.start, week.end]);
    }
    cuts.sort();
    cuts.dedup();
    cuts
}

/// Hour buckets are split at every recorded weekly boundary.
pub(super) fn bucket(at: Timestamp, boundaries: &[Timestamp]) -> Timestamp {
    let hour = Timestamp::from_second(at.as_second().div_euclid(3600) * 3600).expect("existing hour");
    // A known reset establishes the cut even in weeks with no sample. It does
    // not create a historical week in the report's list of observed periods.
    boundaries
        .iter()
        .map(|cut| {
            let weeks = at.duration_since(*cut).as_secs().div_euclid(WEEK_SECONDS);
            *cut + SignedDuration::from_secs(weeks * WEEK_SECONDS)
        })
        .filter(|cut| *cut <= at && *cut > hour)
        .max()
        .unwrap_or(hour)
}
