//! How far what a Claude Code login's record told of its week (`told`) stood
//! from what its usage, read whole for its page, came to at the same moment:
//! the two are reckoned apart, one from the charges the ledger keeps in
//! memory and the other from the entries of its files, and must agree. Each
//! comparison is counted beside the ledger (`told-checks.json`): the whole
//! login's Fable in points of its line, which is what its gauge shows, and
//! each account's use in thousandths of the week's figure. Nothing of it
//! leaves this machine.

use super::allowance::FABLE_LINE;
use super::ledger::Book;
use super::reckoning::Reckoned;
use fastctx_platform::Permissions;
use fastctx_types::usage::{UsageReport, Usd};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

const FILE: &str = "told-checks.json";
/// The latest comparisons kept that stood apart.
const APART_KEPT: usize = 20;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Counted {
    /// When counting began.
    since: Option<Timestamp>,
    /// The whole login's Fable: comparisons, how many stood within one
    /// point of its line and within two, and the latest further apart as
    /// (when, told, read whole).
    fable: Tally,
    /// Each account's use of the week and of Fable, in thousandths of the
    /// week's figure: within two and within ten.
    shares: Tally,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Tally {
    compared: u64,
    near: u64,
    within: u64,
    apart: Vec<(Timestamp, u16, u16)>,
}

impl Tally {
    fn note(&mut self, at: Timestamp, told: u16, read: u16, near: u16, within: u16) {
        self.compared += 1;
        let apart = told.abs_diff(read);
        if apart <= near {
            self.near += 1;
        }
        if apart <= within {
            self.within += 1;
        } else {
            self.apart.push((at, told, read));
            if self.apart.len() > APART_KEPT {
                self.apart.remove(0);
            }
        }
    }
}

/// Holds what the record tells of the login's week now against `report`,
/// the login's usage read whole for one who sees it whole, and counts it.
pub(super) fn note(
    ledger: &Path,
    book: &Book,
    reckoned: &Reckoned,
    report: &UsageReport,
    now: Timestamp,
) -> io::Result<()> {
    let told = super::told::reckon(book, reckoned, now);
    let counted = |account: Option<&fastctx_types::access::HubAccount>| {
        report
            .people
            .iter()
            .filter(|person| account.is_none() || person.account.as_ref() == account)
            .filter_map(|person| person.counted)
            .fold((Usd::ZERO, Usd::ZERO), |(week, fable), counted| {
                (week.saturating_add(counted.week), fable.saturating_add(counted.fable))
            })
    };
    let line = Usd(reckoned.figure.0 / 100 * FABLE_LINE);
    let file = ledger.join(FILE);
    let mut kept: Counted = match fastctx_platform::disk::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Counted::default(),
        Err(error) => return Err(error),
    };
    kept.since.get_or_insert(now);
    let (_, fable) = counted(None);
    kept.fable.note(now, told.fable, super::told::part_of(fable, line, 100), 1, 2);
    for person in &report.people {
        let Some(account) = person.account.as_ref() else { continue };
        let (week, fable) = counted(Some(account));
        let share = told.shares.iter().find(|share| &share.account == account);
        let figure = reckoned.figure;
        kept.shares.note(now, share.map_or(0, |share| share.week), super::told::part_of(week, figure, 1000), 2, 10);
        kept.shares.note(now, share.map_or(0, |share| share.fable), super::told::part_of(fable, figure, 1000), 2, 10);
    }
    let bytes = serde_json::to_vec(&kept).map_err(io::Error::other)?;
    fastctx_platform::publish(&file, &bytes, Permissions::Private)
}

/// What the file beside the ledger at `ledger` counted, for the node's checks
/// (`crate::checks`): the whole login's Fable, and the accounts' parts.
pub(super) fn told(ledger: &Path) -> Option<(fastctx_types::checks::Tally, fastctx_types::checks::Tally)> {
    let counted: Counted = serde_json::from_slice(&fastctx_platform::disk::read(ledger.join(FILE)).ok()?).ok()?;
    let since = counted.since;
    let told = |tally: Tally| {
        let older = tally.apart.len().saturating_sub(fastctx_types::checks::LATEST);
        fastctx_types::checks::Tally {
            since,
            compared: tally.compared,
            near: tally.near,
            within: tally.within,
            apart: tally.apart.into_iter().skip(older).map(|(at, told, read)| (at, told.into(), read.into())).collect(),
        }
    };
    Some((told(counted.fable), told(counted.shares)))
}
