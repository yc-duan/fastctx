//! Each book is independently readable. Bound the number of outgoing reads,
//! and let the first computer that answers populate the screen.

use crate::view::Sub;
use fastctx_client::World;
use fastctx_types::access::Written;
use fastctx_types::activity_book::{BookAnswer, BookQuery, Deed, FileWindow};
use jiff::{Timestamp, tz::TimeZone};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub(super) struct Came {
    pub revision: u64,
    pub machine: Written,
    pub read: Result<Page, String>,
}

pub(super) struct Page {
    pub deeds: Vec<Deed>,
    pub more: bool,
    pub limited: bool,
}

async fn read(world: &World, machine: &Written, from: Timestamp, to: Timestamp, pages: usize) -> Result<Page, String> {
    let mut all = Vec::<Deed>::new();
    let mut before = None;
    for _ in 0..pages {
        let query = BookQuery::Deeds {
            from,
            to,
            limit: 512,
            files: Some(FileWindow { before: before.clone(), path: None, scripts: true }),
        };
        let result = world.book(Some(machine.clone()), query).await.map_err(|error| error.to_string())?;
        let BookAnswer::Deeds { deeds, more, files, .. } = result else {
            return Err("the activity book returned hourly counts".into());
        };
        if before.is_some() && files.is_none() {
            return Ok(Page { deeds: all, more: false, limited: true });
        }
        for mut deed in deeds.into_iter().filter(|d| !d.touched.is_empty()) {
            if let Some(previous) = all.last_mut()
                && previous.number.is_some()
                && previous.number == deed.number
            {
                previous.touched.append(&mut deed.touched);
            } else {
                all.push(deed);
            }
        }
        let copied = files.as_ref().is_some_and(|f| f.copied);
        let next = files.and_then(|f| f.next);
        if !more || next.is_none() || next == before {
            return Ok(Page { deeds: all, more: false, limited: copied || more });
        }
        before = next;
    }
    Ok(Page { deeds: all, more: true, limited: false })
}

pub(super) fn follow(machines: Vec<Written>, days: u64, pages: usize, revision: u64) -> Sub {
    let key = format!("activity:{revision}:{machines:?}");
    Sub::new(key, move |world, tell| async move {
        loop {
            let now = Timestamp::now();
            let today = now.to_zoned(TimeZone::system()).start_of_day().unwrap_or_else(|_| now.to_zoned(TimeZone::UTC));
            let from = today.checked_sub(jiff::Span::new().days(days as i64 - 1)).unwrap_or(today).timestamp();
            let to = now + jiff::SignedDuration::from_secs(60);
            let index = AtomicUsize::new(0);
            let work = || async {
                while let Some(machine) = machines.get(index.fetch_add(1, Ordering::Relaxed)) {
                    let read = read(&world, machine, from, to, pages).await;
                    if !tell.tell(Came { revision, machine: machine.clone(), read }) {
                        return;
                    }
                }
            };
            tokio::join!(work(), work(), work(), work());
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    })
}
