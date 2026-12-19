//! A database's measures among the process's readings, and its write queue
//! among the bounds its health tells of, under the name of its file:
//! `storage.node.write`, `storage.hub.queued` (`specs/world-engine.md`,
//! 量与告警).

use fastctx_platform::health::Bound;
use fastctx_platform::readings::{Counter, Gauge, Timing};
use fastctx_platform::sync::Mutex;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

pub(crate) struct Readings {
    /// The name its measures share, `storage.<file>`.
    pub name: &'static str,
    /// One operation's SQL on the writer.
    pub write: &'static Timing,
    /// A batch's commit, its flush to disk included.
    pub commit: &'static Timing,
    /// The same commits split by the connection's actual synchronous mode.
    pub commit_full: &'static Timing,
    pub commit_relaxed: &'static Timing,
    /// The background fold, the writer's fold inside a commit, and the
    /// writer's idle truncation block different parts of the write path.
    pub checkpoint: &'static Timing,
    pub checkpoint_inline: &'static Timing,
    pub checkpoint_idle: &'static Timing,
    /// A read on its connection.
    pub read: &'static Timing,
    /// A read's wait for a connection, given one or not.
    pub read_wait: &'static Timing,
    pub operations: &'static Counter,
    pub commits: &'static Counter,
    pub failures: &'static Counter,
    /// Operations over the two milliseconds a write may take.
    pub over_budget: &'static Counter,
    /// Operations over twenty milliseconds.
    pub slow: &'static Counter,
    /// Damage SQLite found in an operation.
    pub damaged: &'static Counter,
    pub queued: &'static Gauge,
    pub size: &'static Gauge,
    /// The bytes of one of its pages, which its pages read and logged are
    /// counted in.
    pub page_bytes: &'static Gauge,
    pub log_size: &'static Gauge,
    /// Pages its commits added to the log, where a hook counts them
    /// (`crate::checkpointer`).
    pub log_pages: &'static Counter,
    /// Pages its reads and its writer took from its files, the database's
    /// and its log's, where the connection's cache did not hold them
    /// (`crate::pages`).
    pub read_pages: &'static Counter,
    /// Rows changed, by table (`crate::rows`).
    rows: Mutex<HashMap<String, &'static Counter>>,
    /// The admission slots of the busiest priority.
    pub writes: &'static Bound,
}

static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// `name`, kept for the life of the process once: a process opens a few
/// databases, each under the name of its file, and opens one again at most
/// a few times.
fn interned(name: String) -> &'static str {
    let mut names = NAMES.lock();
    if let Some(name) = names.get(name.as_str()) {
        return name;
    }
    let name: &'static str = Box::leak(name.into_boxed_str());
    names.insert(name);
    name
}

impl Readings {
    pub fn of(path: &Path) -> Self {
        let file = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("database");
        let name = |measure: &str| interned(format!("storage.{file}.{measure}"));
        use fastctx_platform::readings::{counter, gauge, timing};
        Self {
            name: interned(format!("storage.{file}")),
            write: timing(name("write")),
            commit: timing(name("commit")),
            commit_full: timing(name("commit_full")),
            commit_relaxed: timing(name("commit_relaxed")),
            checkpoint: timing(name("checkpoint")),
            checkpoint_inline: timing(name("checkpoint_inline")),
            checkpoint_idle: timing(name("checkpoint_idle")),
            read: timing(name("read")),
            read_wait: timing(name("read_wait")),
            operations: counter(name("operations")),
            commits: counter(name("commits")),
            failures: counter(name("failures")),
            over_budget: counter(name("over_budget")),
            slow: counter(name("slow")),
            damaged: counter(name("damaged")),
            queued: gauge(name("queued")),
            size: gauge(name("bytes")),
            page_bytes: gauge(name("page_bytes")),
            log_size: gauge(name("log_bytes")),
            log_pages: counter(name("log_pages")),
            read_pages: counter(name("read_pages")),
            rows: Mutex::new(HashMap::new()),
            writes: fastctx_platform::health::bound(name("writes")),
        }
    }
}

impl Readings {
    /// The count of rows changed in `table`: a database has the tables of
    /// its schema, each counted under its name for the life of the process.
    pub fn rows(&self, table: &str) -> &'static Counter {
        let mut rows = self.rows.lock();
        if let Some(counter) = rows.get(table) {
            return counter;
        }
        let counter = fastctx_platform::readings::counter(interned(format!("{}.rows.{table}", self.name)));
        rows.insert(table.to_string(), counter);
        counter
    }
}
