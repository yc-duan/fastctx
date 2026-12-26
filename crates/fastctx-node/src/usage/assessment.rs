//! One ledger snapshot per login and pass. Admission and the background
//! publisher apply the same limits to everyone charged for a conversation.

use super::allowance::{UsedUp, assistance, login, outstanding, rolling, whole_fable};
use super::ledger::Book;
use super::recent::Charge;
use super::reckoning::{Reckoned, quota};
use crate::Node;
use fastctx_net::directory::Assist;
use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::residents::About;
use fastctx_types::usage::Usd;
use jiff::{SignedDuration, Timestamp};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const DAY: SignedDuration = SignedDuration::from_hours(24);
const WEEK: SignedDuration = SignedDuration::from_hours(7 * 24);

fn accounts(about: &About) -> &[HubAccount] {
    match &about.acting {
        Acting::Here => &[],
        Acting::Accounts { accounts } => accounts,
    }
}

type Hold = (Option<HubAccount>, UsedUp);

#[derive(Default)]
struct Limits {
    line: Option<UsedUp>,
    capped: HashSet<HubAccount>,
    by_account: HashMap<HubAccount, UsedUp>,
}

impl Limits {
    fn read<'a>(
        node: &Node,
        about: &About,
        people: impl IntoIterator<Item = &'a HubAccount>,
        model: Option<&str>,
    ) -> Self {
        let mut rules = HashMap::new();
        let mut unavailable = Vec::new();
        let agent = about.host.agent.as_str();
        // Directory lookups can read login metadata. Finish them before
        // acquiring the ledger, which is also used by incoming receipts.
        for who in people {
            match assistance(node, about, who) {
                Ok(Some(rule)) if rule.five_hour.is_some() || personal_rule(agent, &rule) => {
                    rules.insert(who.clone(), rule);
                }
                Ok(_) => {}
                Err(error) => {
                    node.log.line(format_args!("identifying the conversation's assistance: {error}"));
                    unavailable.push(who);
                }
            }
        }
        let mut limits = Self::default();
        if (!rules.is_empty() || needs_line(agent, model))
            && let Some(dir) = login(node, about)
        {
            let path = super::ledger(node, agent, &dir);
            match super::with_book(node, &path, |book| Ok(assess(&path, book, agent, &rules, model, Timestamp::now())))
            {
                Ok(checked) => {
                    limits = checked;
                    if agent == "codex"
                        && let Some(model) = model
                        && node.usage.prices.quote(model, None).rates.is_none()
                    {
                        for (who, rule) in &rules {
                            if rule.share.is_some() {
                                limits.by_account.entry(who.clone()).or_insert(UsedUp::Unpriced);
                            }
                        }
                    }
                }
                Err(error) => {
                    node.log.line(format_args!("checking the allowances of {}: {error}", path.display()));
                    limits.by_account.extend(rules.into_keys().map(|who| (who, UsedUp::Unavailable)));
                }
            }
        }
        limits.by_account.extend(unavailable.into_iter().map(|who| (who.clone(), UsedUp::Unavailable)));
        limits
    }

    fn for_conversation(&self, about: &About) -> Option<Hold> {
        if matches!(about.acting, Acting::Here) {
            return self.line.clone().map(|line| (None, line));
        }
        accounts(about)
            .iter()
            .filter_map(|who| self.by_account.get(who).or(self.line.as_ref()).map(|limit| (who, limit)))
            .max_by_key(|(_, limit)| (!limit.fable(), limit.until()))
            .map(|(who, limit)| (Some(who.clone()), limit.clone()))
    }
}

fn personal_rule(agent: &str, rule: &Assist) -> bool {
    match agent {
        "claude" => costs(rule),
        "codex" => rule.share.is_some(),
        _ => false,
    }
}

fn costs(rule: &Assist) -> bool {
    rule.daily.is_some() || rule.share.is_some() || rule.weekly.is_some()
}

fn needs_line(agent: &str, model: Option<&str>) -> bool {
    agent == "claude" && model.is_none_or(fastctx_hosts::claude::pricing::is_fable)
}

/// A background agent has a real login and a chargeable account, not a
/// synthetic resident. Use the same prices, completed receipts and holds.
pub(crate) fn background_allowed(node: &Node, account: &HubAccount, dir: &Path, model: &str, rule: Assist) -> bool {
    if rule.five_hour.is_none() && rule.share.is_none() {
        return true;
    }
    if rule.share.is_some() && node.usage.prices.quote(model, None).rates.is_none() {
        return false;
    }
    let path = super::ledger(node, "codex", dir);
    let rules = HashMap::from([(account.clone(), rule)]);
    super::with_book(node, &path, |book| {
        let limits = assess(&path, book, "codex", &rules, Some(model), Timestamp::now());
        Ok(!limits.by_account.contains_key(account) && limits.line.is_none())
    })
    .unwrap_or(false)
}

pub(crate) fn turn_limit(node: &Node, about: &About, model: Option<&str>) -> Option<Hold> {
    Limits::read(node, about, accounts(about), model).for_conversation(about)
}

/// A login can be recorded as the default or by its explicit home. Keep
/// the directory lookup for each spelling while sharing its ledger gate.
pub(super) struct Restrictions(HashMap<Option<PathBuf>, Limits>);

impl Restrictions {
    pub(super) fn read<'a>(node: &Node, records: impl IntoIterator<Item = &'a About>) -> Self {
        let mut groups = HashMap::new();
        for about in records {
            let (_, people) = groups.entry(&about.home).or_insert_with(|| (about, HashSet::new()));
            people.extend(accounts(about));
        }
        Self(
            groups
                .into_iter()
                .map(|(home, (about, people))| (home.clone(), Limits::read(node, about, people, None)))
                .collect(),
        )
    }

    pub(super) fn of(&self, node: &Node, about: &About) -> Option<Hold> {
        if node.residents.sealed(&about.id).is_some() {
            return Some((None, UsedUp::Sealed));
        }
        if node.residents.stopped(&about.id).is_some() {
            return Some((None, UsedUp::Stopped));
        }
        if let Some(holding) = crate::risk::holding(node, about) {
            return Some((holding.account, UsedUp::Paused { event: holding.event }));
        }
        let limits = self.0.get(&about.home)?;
        if let Some(who) = accounts(about).iter().find(|who| limits.capped.contains(*who)) {
            let turn = node.usage.unpriced.lock().get(&about.id).cloned();
            if let Some(turn) = turn
                && node.residents.now(&about.id).and_then(|now| now.turn).as_ref() == Some(&turn)
            {
                return Some((Some(who.clone()), UsedUp::Unpriced));
            }
        }
        limits.for_conversation(about)
    }
}

/// Group references to charges, keeping the balance rows alive for this
/// assessment only. An eight-day history is never cloned per recipient.
fn assess(
    path: &Path,
    book: &Book,
    agent: &str,
    rules: &HashMap<HubAccount, Assist>,
    model: Option<&str>,
    now: Timestamp,
) -> Limits {
    let personal = rules.values().any(|rule| personal_rule(agent, rule));
    let global = needs_line(agent, model);
    let reckoned = (personal || global).then(|| super::reckoning::of(path, book, agent, now));
    let line = reckoned.as_ref().filter(|_| global).and_then(|reckoned| {
        let spent = whole_fable(book, reckoned, now);
        spent.until.map(|until| UsedUp::FableLine { allowance: spent.allowance, until })
    });
    let mut grouped: HashMap<&HubAccount, Vec<&Charge>> =
        rules.iter().filter(|(_, rule)| personal_rule(agent, rule)).map(|(who, _)| (who, Vec::new())).collect();
    let balances = if personal { outstanding(book) } else { Vec::new() };
    if personal {
        for charge in book.recent.iter().chain(&balances) {
            if charge.at <= now
                && let Some(who) = &charge.who
                && let Some(rows) = grouped.get_mut(who)
            {
                rows.push(charge);
            }
        }
    }
    let mut by_account = HashMap::new();
    for (who, rule) in rules {
        let mut reached = Vec::new();
        if let Some(share) = rule.five_hour
            && let Some(hold) = five_hour(book, share, now)
        {
            reached.push(hold);
        }
        if let Some(reckoned) = &reckoned
            && let Some(rows) = grouped.get_mut(who)
        {
            if agent == "codex" && book.subscription.is_none() {
                reached.push(UsedUp::Subscription);
            } else {
                rows.sort_by_key(|charge| charge.at);
                personal_limits(&mut reached, rule, reckoned, rows, now);
            }
        }
        reached.extend(line.clone());
        // A background pass must publish any all-model hold first. When
        // admission knows the model it can report the last relevant reset.
        let held = reached
            .into_iter()
            .filter(|limit| model.is_none() || limit.applies(model))
            .max_by_key(|limit| (model.is_some() || !limit.fable(), limit.until()));
        if let Some(held) = held {
            by_account.insert(who.clone(), held);
        }
    }
    let capped =
        rules.iter().filter(|(_, r)| agent == "codex" && r.share.is_some()).map(|(who, _)| who.clone()).collect();
    Limits { line, by_account, capped }
}

fn five_hour(book: &Book, share: u8, now: Timestamp) -> Option<UsedUp> {
    let (_, windows) = book.reading.as_ref()?;
    let mut until = None;
    for window in
        windows.iter().filter(|window| window.minutes == Some(300) && window.used_tenths >= u32::from(share) * 10)
    {
        let Some(end) = window.resets_at else { return Some(UsedUp::FiveHour { share, until: None }) };
        if end > now {
            until = until.max(Some(end));
        }
    }
    until.map(|at| UsedUp::FiveHour { share, until: Some(at) })
}

fn personal_limits(reached: &mut Vec<UsedUp>, rule: &Assist, reckoned: &Reckoned, rows: &[&Charge], now: Timestamp) {
    let weekly = rule.share.map(|share| Usd(reckoned.figure.0 / 100 * u64::from(share))).or(rule.weekly);
    if let Some(allowance) = weekly {
        let reset = |cap: Usd, fable: bool| {
            let charged = rows.iter().filter(|row| !fable || row.fable);
            let week = reckoned.week;
            if week.window {
                let spent = charged
                    .filter(|row| row.at >= week.start)
                    .fold(Usd::ZERO, |total, row| total.saturating_add(reckoned.counted(row.at, quota(row))));
                (spent >= cap).then_some(week.end)
            } else {
                let amounts: Vec<_> = charged.map(|row| (row.at, reckoned.counted(row.at, quota(row)))).collect();
                rolling(&amounts, cap, WEEK, now)
            }
        };
        if let Some(until) = reset(allowance, false) {
            reached.push(UsedUp::Weekly { allowance, until });
        }
        if rule.agent.as_str() == "codex" {
            return;
        }
        let allowance = Usd(allowance.0 / 2);
        if let Some(until) = reset(allowance, true) {
            reached.push(UsedUp::Fable { allowance, until });
        }
    }
    if let Some(allowance) = rule.daily {
        let daily: Vec<_> = rows.iter().map(|row| (row.at, row.usd)).collect();
        if let Some(until) = rolling(&daily, allowance, DAY, now) {
            reached.push(UsedUp::Daily { allowance, until });
        }
    }
}
