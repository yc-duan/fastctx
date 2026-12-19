//! Selection is a bandwidth optimization. At capacity, one stream reverts
//! to the same authorized metadata feed used by non-selective clients.
//! Delivery still checks ownership for every hint.

use fastctx_types::AccountName;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One entry covers a validated record name or listing id and the
/// enclosing account. Bound both long-lived readers and the whole hub.
const PER_STREAM: usize = 4096;

pub(super) struct Budget {
    used: AtomicUsize,
    limit: usize,
    high: &'static fastctx_platform::health::Bound,
}

pub(super) static BUDGET: LazyLock<Budget> = LazyLock::new(|| {
    let memory = fastctx_platform::memory::physical().unwrap_or(1 << 30);
    Budget {
        used: AtomicUsize::new(0),
        limit: usize::try_from((memory / 16 / 1024).max(1)).unwrap_or(usize::MAX),
        high: fastctx_platform::health::bound("hub.record_subscriptions"),
    }
});

impl Budget {
    fn reserve(&self) -> bool {
        let taken = self.used.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
            used.checked_add(1).filter(|next| *next <= self.limit)
        });
        self.high.note(self.used.load(Ordering::Relaxed), self.limit);
        taken.is_ok()
    }
}

#[derive(Default)]
struct Reader {
    keys: BTreeSet<Box<str>>,
    lists: BTreeSet<Box<str>>,
    /// Each window owns its watch. Closing one leaves the others subscribed.
    documents: BTreeMap<Box<str>, BTreeSet<Box<str>>>,
}

pub(super) enum Interest<'a> {
    Key(&'a str),
    List(&'a str),
    Document(&'a str, &'a str),
}

impl Reader {
    fn entries(&mut self, interest: &Interest<'_>) -> &mut BTreeSet<Box<str>> {
        match interest {
            Interest::Key(_) => &mut self.keys,
            Interest::List(_) => &mut self.lists,
            Interest::Document(key, _) => self.documents.entry((*key).into()).or_default(),
        }
    }
}

pub(super) struct Selection {
    readers: BTreeMap<AccountName, Reader>,
    size: usize,
    budget: &'static Budget,
}

impl Drop for Selection {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.size, Ordering::Relaxed);
    }
}

impl Selection {
    pub(super) fn new(budget: &'static Budget) -> Self {
        Self { readers: BTreeMap::new(), size: 0, budget }
    }

    pub(super) fn wants(&self, account: &AccountName, key: &str) -> bool {
        self.readers.get(account).is_some_and(|reader| {
            !reader.lists.is_empty() || reader.keys.contains(key) || reader.documents.contains_key(key)
        })
    }

    /// Returns false only when continuing precise filtering would exceed a bound.
    pub(super) fn set(&mut self, account: &AccountName, interest: Interest<'_>, following: bool) -> bool {
        let name = match interest {
            Interest::Key(name) | Interest::List(name) | Interest::Document(_, name) => name,
        };
        if let Some(reader) = self.readers.get_mut(account) {
            let entries = reader.entries(&interest);
            if !following {
                if entries.remove(name) {
                    self.size -= 1;
                    self.budget.used.fetch_sub(1, Ordering::Relaxed);
                }
                if let Interest::Document(key, _) = interest
                    && entries.is_empty()
                {
                    reader.documents.remove(key);
                }
                if reader.keys.is_empty() && reader.lists.is_empty() && reader.documents.is_empty() {
                    self.readers.remove(account);
                }
                return true;
            }
            if entries.contains(name) {
                return true;
            }
        } else if !following {
            return true;
        }
        if self.size >= PER_STREAM || !self.budget.reserve() {
            return false;
        }
        self.size += 1;
        self.readers.entry(account.clone()).or_default().entries(&interest).insert(name.into());
        true
    }
}
