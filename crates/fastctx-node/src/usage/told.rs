//! What a metered login's ledger comes to this week, as the login's
//! record tells it (`fastctx_types::logins::LedgerWeek`): how far Fable came
//! toward the whole login's line, what each account the login assists used,
//! and when the week ends. The pages show these at once rather than fetch
//! the login's usage and reckon them themselves. They are rounded to what
//! the pages show, and a change in what the accounts used alone is told at
//! most once a minute: other machines fetch the record again whenever it
//! changes.

use super::allowance::{outstanding, whole_fable};
use super::ledger::Book;
use super::reckoning::{Reckoned, quota};
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubAccount;
use fastctx_types::logins::{LedgerWeek, WeekEstimate, WeekShare};
use fastctx_types::usage::Usd;
use jiff::{SignedDuration, Timestamp};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The least time between two tellings of a login's week that differ only
/// in what the accounts it assists used.
const SHARES_APART: Duration = Duration::from_secs(60);
const WEEK: SignedDuration = SignedDuration::from_hours(7 * 24);

/// What was last told of each login's week, by its ledger, and when.
#[derive(Default)]
pub(crate) struct Told {
    last: Mutex<HashMap<PathBuf, (Instant, LedgerWeek)>>,
}

impl Told {
    pub(super) fn forget(&self, path: &Path) {
        self.last.lock().remove(path);
    }
}

/// The week of the metered login `dir` to tell in its record; none
/// where its ledger cannot be read now.
pub(crate) fn week(node: &Node, agent: &str, dir: &Path, account: Option<&str>) -> Option<LedgerWeek> {
    let path = super::ledger(node, agent, dir);
    let now = Timestamp::now();
    let fresh = super::open::ledger(node, &path).available(account, |book| {
        let reckoned = super::reckoning::of(&path, book, agent, now);
        reckon(book, &reckoned, now)
    })?;
    let mut last = node.usage.told.last.lock();
    if let Some((at, told)) = last.get(&path)
        && told.codex_base == fresh.codex_base
        && told.fable == fresh.fable
        && told.fable_held == fresh.fable_held
        && told.ends == fresh.ends
        && told.total.map(|t| t.figure) == fresh.total.map(|t| t.figure)
        && ((told.shares == fresh.shares && told.total == fresh.total) || at.elapsed() < SHARES_APART)
    {
        return Some(told.clone());
    }
    last.insert(path, (Instant::now(), fresh.clone()));
    Some(fresh)
}

/// The week as it stands at `now`: the whole login's Fable as its line
/// counts it (`allowance::whole_fable`), and each account's use as its
/// assistance counts it (`assessment`), of this week where a
/// reading of the vendor's told it, else of the last seven days.
pub(super) fn reckon(book: &Book, reckoned: &Reckoned, now: Timestamp) -> LedgerWeek {
    let line = book.subscription.is_none().then(|| whole_fable(book, reckoned, now));
    let week = reckoned.week;
    let mut used: BTreeMap<HubAccount, (Usd, Usd)> = BTreeMap::new();
    let mut total = Usd::ZERO;
    for charge in book.recent.iter().chain(&outstanding(book)) {
        let within = if week.window { charge.at >= week.start } else { charge.at > now - WEEK };
        if charge.at > now || !within {
            continue;
        }
        let spent = quota(charge);
        let spent = if week.window || reckoned.subscription { reckoned.counted(charge.at, spent) } else { spent };
        // Local sessions without an account also count against the whole login.
        total = total.saturating_add(spent);
        let Some(who) = charge.who.clone() else { continue };
        let (all, fable) = used.entry(who).or_insert((Usd::ZERO, Usd::ZERO));
        *all = all.saturating_add(spent);
        if charge.fable {
            *fable = fable.saturating_add(spent);
        }
    }
    LedgerWeek {
        codex_base: reckoned.subscription.then_some(reckoned.base),
        total: Some(WeekEstimate {
            figure: reckoned.figure,
            spent: Usd(total.0.saturating_add(500_000) / 1_000_000 * 1_000_000),
        }),
        fable: line.as_ref().map_or(0, |line| part_of(line.spent, line.allowance, 100)),
        fable_held: line.is_some_and(|line| line.until.is_some()),
        shares: used
            .into_iter()
            .map(|(account, (all, fable))| WeekShare {
                account,
                week: part_of(all, reckoned.figure, 1000),
                fable: part_of(fable, reckoned.figure, 1000),
            })
            .collect(),
        ends: week.window.then_some(week.end),
    }
}

/// `part` of `whole`, of `of`, to the nearest.
pub(super) fn part_of(part: Usd, whole: Usd, of: u128) -> u16 {
    let whole = u128::from(whole.0.max(1));
    ((u128::from(part.0) * of + whole / 2) / whole).min(u128::from(u16::MAX)) as u16
}
