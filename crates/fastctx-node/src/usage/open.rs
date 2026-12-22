//! A login's committed windows stay readable while a usage report builds
//! the day index. Admission and accounting still use the ledger itself.

use super::ledger::{Book, Reading};
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::agents::AgentLimits;
use jiff::Timestamp;
use std::{io, path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Ledger {
    book: Mutex<Book>,
    // The book may publish here, but readers drop this lock before opening it.
    latest: Mutex<Option<Latest>>,
}

#[derive(Default)]
struct Latest {
    first: Option<String>,
    plan: Option<fastctx_types::usage::Usd>,
    selected: Option<(Timestamp, String)>,
    reading: Option<Reading>,
}

pub(super) fn ledger(node: &Node, path: &Path) -> Arc<Ledger> {
    let mut books = node.usage.books.lock();
    if let Some(ledger) = books.get(path) {
        return ledger.clone();
    }
    books.entry(path.to_path_buf()).or_default().clone()
}

impl Ledger {
    pub(super) fn first(&self) -> Option<Option<String>> {
        self.latest.lock().as_ref().map(|latest| latest.first.clone())
    }

    pub(super) fn selected(&self, account: &str, at: Timestamp) -> bool {
        let latest = self.latest.lock();
        latest
            .as_ref()
            .and_then(|latest| latest.selected.as_ref())
            .is_some_and(|(since, old)| *since > at || old == account)
    }

    pub(super) fn matches_plan(&self, account: Option<&str>, base: Option<fastctx_types::usage::Usd>) -> bool {
        self.latest.lock().as_ref().is_some_and(|v| {
            account.is_none_or(|account| v.selected.as_ref().is_some_and(|(_, id)| id == account)) && v.plan == base
        })
    }

    fn publish(&self, book: &Book) {
        let mut latest = self.latest.lock();
        if !book.valid {
            *latest = None;
            return;
        }
        let current = latest.get_or_insert_default();
        current.plan = book.subscription.map(|s| s.base);
        if current.selected.as_ref() != book.accounts.last() {
            current.first = book.accounts.first().map(|(_, key)| key.clone());
            current.selected = book.accounts.last().cloned();
        }
        if current.reading != book.reading {
            current.reading.clone_from(&book.reading);
        }
    }

    pub(super) fn apply<T>(
        &self,
        node: &Node,
        path: &Path,
        f: impl FnOnce(&mut Book) -> io::Result<T>,
    ) -> io::Result<T> {
        // Both another holder and this operation can wait for durable
        // ledger appends. Neither wait may stop the event loop.
        fastctx_platform::roles::in_place("reading or writing usage", || self.with_file(node, path, f))
    }

    fn with_file<T>(&self, node: &Node, path: &Path, f: impl FnOnce(&mut Book) -> io::Result<T>) -> io::Result<T> {
        let mut book = self.book.lock();
        let result = (|| {
            if !book.valid {
                book.load(path)?;
                self.publish(&book);
            }
            book.sharing = Some(crate::timeline::born_shared::now(node));
            book.history.lasting = !node.earlier.usage_days_earlier();
            f(&mut book)
        })();
        self.publish(&book);
        let mut failures = node.usage.failures.lock();
        match &result {
            Ok(_) => {
                failures.remove(path);
            }
            Err(error) => {
                failures.insert(path.to_path_buf(), error.to_string());
            }
        }
        result
    }

    /// A derived weekly estimate can wait for the next pass. Do not tie up a
    /// second reader behind a slow report, or mix two sign-ins in one row.
    pub(super) fn available<T>(&self, account: Option<&str>, f: impl FnOnce(&Book) -> T) -> Option<T> {
        let book = self.book.try_lock()?;
        if !book.valid || !matches_account(account, book.accounts.last()) {
            return None;
        }
        Some(f(&book))
    }
}

// Older ledgers had no account markers until the first login was identified.
fn matches_account(expected: Option<&str>, selected: Option<&(Timestamp, String)>) -> bool {
    expected.zip(selected).is_none_or(|(expected, (_, current))| expected == current)
}

pub(crate) fn display_limits(
    node: &Node,
    agent: &str,
    dir: &Path,
    account: Option<&str>,
) -> io::Result<Option<AgentLimits>> {
    let path = super::ledger(node, agent, dir);
    let ledger = ledger(node, &path);
    if ledger.latest.lock().is_none() {
        ledger.apply(node, &path, |_| Ok(()))?;
    }
    let latest = ledger.latest.lock();
    let current = latest.as_ref().ok_or_else(|| io::Error::other("the usage ledger is being reloaded"))?;
    if !matches_account(account, current.selected.as_ref()) {
        return Err(io::Error::other("the login changed while reading its usage"));
    }
    Ok(current.reading.clone().map(|(observed_at, windows)| AgentLimits { observed_at, windows, credits: None }))
}
