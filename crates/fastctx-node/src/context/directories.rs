//! A revision is a usable basis for a directory delta only after the
//! host has acknowledged it. Keep hashes in RAM. Missing bases, removals
//! and a change of scope always send a replacement.

use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

type Hash = [u8; 32];
type Key = (ResidentId, String);
#[derive(Default)]
pub(super) struct Delivered(Mutex<BTreeMap<Key, Arc<Basis>>>);

struct Basis {
    revision: u64,
    outside: Hash,
    rows: BTreeMap<Hash, Hash>,
}

fn row(line: &str) -> Option<Hash> {
    if !line.starts_with("#p") && !line.starts_with("#t") && !line.starts_with('~') {
        return None;
    }
    let key = line.split_whitespace().next()?;
    Some(Sha256::digest(key.as_bytes()).into())
}

impl Basis {
    fn read(revision: u64, text: &str) -> Option<Self> {
        let mut outside = Sha256::new();
        let mut rows = BTreeMap::new();
        let mut directory = !text.contains("\n[Memory directory]\n");
        for line in text.lines() {
            if line == "[Memory directory]" {
                directory = true;
            }
            if directory && let Some(id) = row(line) {
                if rows.insert(id, Sha256::digest(line.as_bytes()).into()).is_some() {
                    return None;
                }
            } else {
                outside.update(line.as_bytes());
                outside.update(b"\n");
            }
        }
        Some(Self { revision, outside: outside.finalize().into(), rows })
    }
}

impl Delivered {
    pub fn remove(&self, id: &ResidentId) {
        self.0.lock().retain(|(resident, _), _| resident != id);
    }

    pub fn confirmed(&self, id: &ResidentId, name: &str, revision: u64) -> bool {
        self.0.lock().get(&(id.clone(), name.to_owned())).is_some_and(|basis| basis.revision >= revision)
    }

    pub fn confirm(&self, id: &ResidentId, name: &str, revision: u64, text: &str) {
        let key = (id.clone(), name.to_owned());
        if self.0.lock().get(&key).is_some_and(|b| b.revision >= revision) {
            return;
        }
        let Some(basis) = Basis::read(revision, text) else { return };
        let mut all = self.0.lock();
        if all.len() >= 512 && !all.contains_key(&key) {
            all.pop_first();
        }
        if all.get(&key).is_none_or(|old| old.revision < revision) {
            all.insert(key, Arc::new(basis));
        }
    }

    pub fn changes(&self, id: &ResidentId, name: &str, seen: u64, text: &str) -> Option<String> {
        let prior = self.0.lock().get(&(id.clone(), name.into())).cloned()?;
        if prior.revision != seen || text.is_empty() {
            return None;
        }
        let next = Basis::read(seen, text)?;
        if prior.outside != next.outside || prior.rows.keys().any(|id| !next.rows.contains_key(id)) {
            return None;
        }
        let mut changes = String::new();
        let mut directory = !text.contains("\n[Memory directory]\n");
        for line in text.lines() {
            if line == "[Memory directory]" {
                directory = true;
            }
            if directory
                && let Some(id) = row(line)
                && prior.rows.get(&id) != next.rows.get(&id)
            {
                changes.push_str(line);
                changes.push('\n');
            }
        }
        if changes.is_empty() {
            return None;
        }
        let detail = format!("New or changed directory entries. Other entries still apply.\n{changes}");
        (detail.len() < text.len()).then_some(detail)
    }
}
