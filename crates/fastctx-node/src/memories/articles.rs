//! Cache only bodies that a reader explicitly asked for. A directory
//! revision, not a cache hit, grants access to the corresponding content.

use super::Library;
use fastctx_net::memories;
use fastctx_platform::sync::Mutex;
use fastctx_types::memories::{Book, Entry};
use std::{collections::BTreeMap, sync::Arc, time::Instant};

const KEPT: usize = 16 * 1024 * 1024;
const COUNT: usize = 512;

#[derive(Default)]
pub(super) struct Articles(Mutex<Cache>);

#[derive(Default)]
struct Cache {
    bytes: usize,
    entries: BTreeMap<String, (Instant, usize, Arc<Entry>)>,
}

impl Articles {
    pub fn clear(&self) {
        let previous = std::mem::take(&mut *self.0.lock());
        drop(previous);
    }

    fn get(&self, key: &str) -> Option<Arc<Entry>> {
        let mut cache = self.0.lock();
        let (at, _, item) = cache.entries.get_mut(key)?;
        *at = Instant::now();
        Some(item.clone())
    }

    fn retain(&self, key: String, size: usize, entry: Arc<Entry>) {
        if size > KEPT {
            return;
        }
        let mut cache = self.0.lock();
        if cache.entries.contains_key(&key) {
            return;
        }
        while cache.entries.len() >= COUNT || cache.bytes + size > KEPT {
            let Some(old) = cache.entries.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone()) else { break };
            if let Some((_, amount, _)) = cache.entries.remove(&old) {
                cache.bytes -= amount;
            }
        }
        cache.entries.insert(key, (Instant::now(), size, entry));
        cache.bytes += size;
    }

    pub async fn fill(&self, library: &Library, version: Option<u64>, book: &mut Book) -> Result<(), String> {
        let mut missing = Vec::new();
        for (index, entry) in book.entries.iter_mut().enumerate() {
            let Some(r) = entry.reference.as_ref() else { continue };
            if let Some(stored) = self.get(&r.digest) {
                *entry = (*stored).clone();
            } else {
                missing.push((index, r.digest.clone(), r.bytes));
            }
        }
        if missing.is_empty() {
            return Ok(());
        }
        if let Some(replica) = &library.replica {
            fastctx_client::memories::fill_local(replica, &library.link, &library.account().account, book).await;
        }
        if book.entries.iter().any(|e| e.reference.is_some()) {
            let count = book.entries.iter().filter(|e| e.reference.is_some()).count();
            fastctx_platform::readings::counter("memories.topic.remote").add(count as u64);
            memories::fill(&library.link, &library.account().account, version, book).await?;
        }
        for (i, key, size) in missing {
            self.retain(key, size, Arc::new(book.entries[i].clone()));
        }
        Ok(())
    }
}
