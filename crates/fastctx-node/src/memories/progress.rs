//! Checkpoints contain only positions. Unchanged topics never travel
//! with an acknowledgement. Failure leaves the source eligible for retry.

use super::Library;
use fastctx_net::memories;
use fastctx_types::memories::{Checkpoint, Progress};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Tracker {
    loaded: BTreeMap<String, (Option<u64>, Progress)>,
}

impl Tracker {
    async fn load(&mut self, library: &Library, key: &str) -> Result<&mut (Option<u64>, Progress), String> {
        if !self.loaded.contains_key(key) {
            let (version, progress) =
                memories::read::<Progress>(&library.link, &library.account().account, key).await?;
            if self.loaded.len() >= 64 {
                self.loaded.pop_first();
            }
            self.loaded.insert(key.into(), (version, progress.unwrap_or_default()));
        }
        Ok(self.loaded.get_mut(key).expect("progress loaded"))
    }

    pub async fn get(&mut self, library: &Library, subject: &str) -> Result<Checkpoint, String> {
        let (key, hash) = Progress::key(subject);
        Ok(self.load(library, &key).await?.1.positions.get(&hash).cloned().unwrap_or_default())
    }

    pub async fn save(&mut self, library: &Library, subject: &str, checkpoint: Checkpoint) -> Result<(), String> {
        let (key, hash) = Progress::key(subject);
        for _ in 0..4 {
            let entry = self.load(library, &key).await?;
            if entry.1.positions.get(&hash) == Some(&checkpoint) {
                return Ok(());
            }
            let change = Progress {
                settings: library.revision,
                positions: BTreeMap::from([(hash.clone(), checkpoint.clone())]),
            };
            let version = memories::write(&library.link, &library.account().account, &key, entry.0, &change).await;
            match version {
                Ok(version) => {
                    entry.0 = Some(version);
                    entry.1.positions.insert(hash, checkpoint);
                    return Ok(());
                }
                Err(error) => {
                    self.loaded.remove(&key);
                    if error != "memories changed while being updated" {
                        return Err(error);
                    }
                }
            }
        }
        Err("the delivery ledger changed repeatedly".into())
    }
}
