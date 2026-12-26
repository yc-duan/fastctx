//! A disposable, change-fed lens on the existing timeline. Each node or
//! replica owns its own cache. There is no new persistent or synced state.
//! Cold scans yield between bounded reads; concurrent viewers share them.

mod bands;
mod calls;
mod codex;
mod events;
mod labels;
mod meters;
mod report;
mod row;
mod source;

use row::{Indexed, Row};

pub use events::text_bytes;
pub use source::Source;

use fastctx_platform::sync::Mutex;
use fastctx_types::ipc::Failure;
use fastctx_types::timeline_usage::{Query, Reading, Report};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CACHE_BYTES: usize = 64 << 20;
const MAX_ENTRIES: usize = 12;
const SLICE: Duration = Duration::from_millis(450);
const IDLE: Duration = Duration::from_secs(180);

#[derive(Default)]
struct Book {
    through: u64,
    older: Option<fastctx_content::Place>,
    turn_totals: bool,
    examined: u64,
    row_bytes: usize,
    retired: usize,
    rows: HashSet<Indexed>,
    names: labels::Names,
    labels: labels::Labels,
    snapshot: Option<report::Snapshot>,
    last: Option<(Query, Report)>,
}

impl Book {
    fn apply(&mut self, id: Vec<u8>, order: Vec<u8>, body: Option<&[u8]>) {
        self.examined += 1;
        let before = self.rows.take(id.as_slice());
        let after = body.and_then(|json| events::project(json, self.turn_totals, &mut self.names, &mut self.labels));
        if before.is_none() && after.is_none() {
            return;
        }
        self.last = None;
        if let Some(Indexed(row)) = before {
            self.snapshot = None;
            self.row_bytes -= row.footprint();
            self.retired += 1;
        }
        if let Some(fact) = after {
            let row = Row::new(id, order, fact);
            self.row_bytes += row.footprint();
            if self.snapshot.as_mut().is_some_and(|snapshot| !snapshot.appended(&row)) {
                self.snapshot = None;
            }
            self.rows.insert(Indexed(row));
        }
    }

    fn bytes(&self) -> usize {
        self.row_bytes
            + self.rows.capacity() * 11
            + self.names.footprint()
            + self.labels.footprint()
            + self.snapshot.as_ref().map_or(0, report::Snapshot::overhead)
    }

    fn checkpoint(&mut self) -> Result<(), Failure> {
        if self.retired > 1024.max(self.rows.len() / 3) {
            self.retired = 0;
            self.names.prune();
            if self.rows.capacity() > self.rows.len().saturating_mul(3) {
                self.rows.shrink_to_fit();
            }
        }
        self.labels.flush().map_err(preview_error)
    }

    fn report(&mut self, query: Query) -> Result<Reading, Failure> {
        if let Some((previous, result)) = &self.last
            && previous == &query
        {
            return Ok(Reading::Ready { report: Box::new(result.clone()) });
        }
        let view = self.snapshot.get_or_insert_with(|| report::Snapshot::new(self.rows.iter().map(|r| &r.0)));
        let result = view.report(&query, &mut self.labels).map_err(preview_error)?;
        self.last = Some((query, result.clone()));
        Ok(Reading::Ready { report: Box::new(result) })
    }
}

fn preview_error(error: std::io::Error) -> Failure {
    Failure::new(format!("reading this conversation's tool previews: {error}"))
}

#[derive(Default)]
struct Pool {
    // An empty slot is checked out. No lock is held during a storage
    // read, a fold, or the destruction of an evicted book.
    slots: HashMap<String, Option<(Instant, Book)>>,
    expiring: bool,
}

#[derive(Default, Clone)]
pub struct Cache(Arc<Mutex<Pool>>);

struct Lease {
    cache: Cache,
    key: String,
    book: Book,
    keep: bool,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut retired = Vec::new();
        let mut pool = self.cache.0.lock();
        if !self.keep {
            pool.slots.remove(&self.key);
            return;
        }
        let book = std::mem::take(&mut self.book);
        pool.slots.insert(self.key.clone(), Some((Instant::now(), book)));
        let mut bytes: usize = pool.slots.values().flatten().map(|(_, book)| book.bytes()).sum();
        while bytes > CACHE_BYTES || pool.slots.len() > MAX_ENTRIES {
            let oldest = pool
                .slots
                .iter()
                .filter_map(|(k, slot)| {
                    let (used, book) = slot.as_ref()?;
                    Some((k, (book.last.is_none(), *used)))
                })
                .filter(|(key, _)| *key != &self.key)
                .min_by_key(|(_, used)| *used)
                .map(|(key, _)| key.clone());
            let Some(key) = oldest else { break };
            if let Some(Some((_, book))) = pool.slots.remove(&key) {
                bytes -= book.bytes();
                retired.push(book);
            }
        }
    }
}

impl Cache {
    /// One dormant timer for the whole pool, only while it has readers.
    /// Large tables are released on a blocking worker outside the pool lock.
    fn expire(&self) {
        let mut pool = self.0.lock();
        if pool.expiring || pool.slots.is_empty() {
            return;
        }
        pool.expiring = true;
        drop(pool);
        let weak = Arc::downgrade(&self.0);
        fastctx_platform::lasting::spawn(move || {
            let weak = weak.clone();
            async move {
                loop {
                    tokio::time::sleep(IDLE).await;
                    let Some(pool) = weak.upgrade() else { break };
                    let empty = fastctx_platform::task::blocking(move || {
                        let mut retired = Vec::new();
                        let mut pool = pool.lock();
                        pool.slots.retain(|_, value| {
                            if value.as_ref().is_some_and(|(at, _)| at.elapsed() >= IDLE) {
                                retired.push(value.take());
                                false
                            } else {
                                true
                            }
                        });
                        pool.expiring = !pool.slots.is_empty();
                        !pool.expiring
                    })
                    .await;
                    if empty {
                        break;
                    }
                }
            }
        });
    }

    fn acquire(&self, key: String) -> Option<Lease> {
        let mut pool = self.0.lock();
        if pool.slots.values().filter(|slot| slot.is_none()).count() >= 2 {
            return None;
        }
        let book = match pool.slots.get_mut(&key) {
            Some(slot) => slot.take()?.1,
            None => {
                // Finish a large cold read before competing cold readers can
                // repeatedly evict each other's progress between slices.
                if pool.slots.values().flatten().any(|(at, b)| {
                    b.last.is_none() && b.bytes() > CACHE_BYTES / 4 && at.elapsed() < Duration::from_secs(4)
                }) {
                    return None;
                }
                pool.slots.insert(key.clone(), None);
                Book::default()
            }
        };
        Some(Lease { cache: self.clone(), key, book, keep: false })
    }

    /// A partial replica returns None: ask the origin instead. A cold
    /// reader can be cancelled simply by not requesting another slice.
    pub async fn read(&self, source: Source, query: Query) -> Result<Option<Reading>, Failure> {
        if query.search.len() > 512 || query.tool.as_ref().is_some_and(|name| name.len() > 512) {
            return Err(Failure::not_run("the tool name is too long"));
        }
        if let Some(anchor) = &query.anchor {
            if anchor.place.item.len() > 512 || anchor.place.order.len() > 512 {
                return Err(Failure::not_run("invalid tool page anchor"));
            }
            crate::timeline_copy::decode_place(anchor.place.clone())?;
        }
        let cache = self.clone();
        let result = fastctx_platform::task::blocking(move || {
            if source.complete()?.is_none() {
                return Ok(None);
            }
            let Some(mut lease) = cache.acquire(source.key()) else {
                return Ok(Some(Reading::Preparing { examined: 0 }));
            };
            let until = Instant::now() + SLICE;
            let book = &mut lease.book;
            book.turn_totals = source.turn_totals();
            let mut result = loop {
                let more = source.advance(book)?;
                book.checkpoint()?;
                if book.bytes() > CACHE_BYTES {
                    return Err(Failure::new("this timeline exceeds the memory budget for usage analysis"));
                }
                if !more {
                    break book.report(query)?;
                }
                if Instant::now() >= until {
                    break Reading::Preparing { examined: book.examined };
                }
            };
            let Some(current) = source.complete()? else { return Ok(None) };
            if !source.same_era(book.through)? {
                return Ok(Some(Reading::Preparing { examined: 0 }));
            }
            if let Reading::Ready { report } = &mut result {
                report.previous_copy = !current;
            }
            lease.keep = true;
            Ok(Some(result))
        })
        .await;
        self.expire();
        result
    }
}
