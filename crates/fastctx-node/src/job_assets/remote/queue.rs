//! Indexed conversation records are purged with their conversation. They
//! survive a restart, including one after recording the last output byte.

use super::{Arc, Capture, Node, Sender, Transfer};
use crate::records;
use fastctx_platform::task::blocking;
use fastctx_storage::Priority;
use futures_util::{StreamExt, stream::FuturesUnordered};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, time::Duration};

const FAMILY: &str = "collect-output";
const PARALLEL: usize = 3;
/// Cap durable queue retries at 15 minutes so offline peers do not churn SQLite every ~30s.
const LONGEST_RETRY: Duration = Duration::from_secs(15 * 60);

fn retry_wait(failures: u32) -> Duration {
    let ceiling_secs = 2_u64
        .saturating_mul(1_u64 << failures.saturating_sub(1).min(10))
        .min(LONGEST_RETRY.as_secs());
    let floor_ms = (ceiling_secs * 500).max(2_000);
    let span_ms = (ceiling_secs * 1_000).saturating_sub(floor_ms).max(1);
    let jitter_ms = (Timestamp::now().as_nanosecond().unsigned_abs() as u64) % span_ms;
    Duration::from_millis(floor_ms + jitter_ms)
}

#[derive(Deserialize, Serialize)]
struct Pending {
    transfer: Transfer,
    failures: u32,
    due: Timestamp,
}

/// Stage collection in the same transaction as the job's terminal
/// measurement. The transfer itself runs only after commit.
pub(crate) fn remember_in(rows: &records::Rows<'_>, sender: Sender, capture: Capture) -> fastctx_storage::Result<bool> {
    let task = Pending { transfer: Transfer { sender, capture }, failures: 0, due: Timestamp::now() };
    let key = task.transfer.name();
    if rows.exists(FAMILY, &key)? {
        return Ok(false);
    }
    let order = (task.due.as_nanosecond() ^ i128::MIN).to_be_bytes();
    rows.put_raw_ordered(FAMILY, &key, &records::encode(&task)?, &order)?;
    Ok(true)
}

// Entries stay in the index during transfer. Reading the first PARALLEL
// entries always covers every vacant slot, even if all active ones are first.
fn pending(node: &Node) -> io::Result<Vec<(String, Pending)>> {
    node.database
        .read_background_now(|db| {
            db.prepare_cached(
                "SELECT identity,body FROM conversation_records r WHERE family='collect-output'
             AND NOT EXISTS(SELECT 1 FROM node_conversation_transfers t WHERE t.name=r.conversation AND t.rejected=0)
             ORDER BY arrival,identity LIMIT ?1",
            )?
            .query_map([PARALLEL as i64], |row| Ok((row.get(0)?, row.get::<_, Vec<u8>>(1)?)))?
            .map(|row| {
                let (key, value) = row?;
                Ok((key, records::decode(&value)?))
            })
            .collect()
        })
        .map_err(io::Error::other)
}

pub(crate) fn start(node: &Arc<Node>) {
    let weak = Arc::downgrade(node);
    let changes = node.collect_output.subscribe();
    fastctx_platform::lasting::spawn(move || {
        let (weak, mut changes) = (weak.clone(), changes.clone());
        async move {
            // A previous worker can stop after the durable end but before
            // recording even one failed attempt. Check those entries too.
            let started = Timestamp::now();
            let mut active = HashSet::new();
            let mut requests = FuturesUnordered::new();
            let mut pause = None;
            while let Some(node) = weak.upgrade() {
                changes.borrow_and_update();
                if active.len() < PARALLEL && pause.is_none() {
                    let reading = node.clone();
                    match blocking(move || pending(&reading)).await {
                        Ok(rows) => {
                            for (key, task) in rows {
                                if active.contains(&key) {
                                    continue;
                                }
                                if let Ok(wait) = Duration::try_from(task.due.duration_since(Timestamp::now())) {
                                    pause = Some(wait.min(LONGEST_RETRY));
                                    break;
                                }
                                active.insert(key.clone());
                                let recover = task.failures != 0 || task.due <= started;
                                requests.push(run(node.clone(), key, task, recover));
                            }
                        }
                        Err(error) => {
                            node.log.line(format_args!("reading outstanding output receipts: {error}"));
                            pause = Some(Duration::from_secs(5));
                        }
                    }
                }
                drop(node);
                tokio::select! {
                    Some((key, result)) = requests.next(), if !requests.is_empty() => {
                        active.remove(&key);
                        pause = None;
                        if let Err(error) = result && let Some(node) = weak.upgrade() {
                            node.log.line(format_args!("saving output collection progress: {error}"));
                            pause = Some(Duration::from_secs(5));
                        }
                    }
                    change = changes.changed(), if active.len() < PARALLEL => {
                        if change.is_err() { return; }
                        pause = None;
                    }
                    () = tokio::time::sleep(pause.unwrap_or_default()), if pause.is_some() => {
                        pause = None;
                    }
                }
            }
        }
    });
}

async fn run(node: Arc<Node>, key: String, mut task: Pending, recover: bool) -> (String, io::Result<()>) {
    let retry = !super::request::collect(&node, &task.transfer, recover).await;
    let directory = node.world.conversation(&task.transfer.capture.resident);
    let id = key.clone();
    let saved = blocking(move || {
        records::write_at(&directory, Priority::Background, 1024, move |rows| {
            if !retry {
                rows.delete(FAMILY, &id)?;
            } else if rows.exists(FAMILY, &id)? {
                task.failures = task.failures.saturating_add(1);
                let wait = retry_wait(task.failures);
                task.due = Timestamp::now() + wait;
                rows.put_ordered(FAMILY, &id, &task, task.due)?;
            }
            Ok(())
        })
    })
    .await;
    (key, saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_wait_grows_exponentially_and_caps_at_longest_retry() {
        let first = retry_wait(1);
        assert_eq!(first, Duration::from_secs(2));
        let later = retry_wait(8);
        assert!(later >= Duration::from_secs(128) && later <= Duration::from_secs(256));
        let capped = retry_wait(10_000);
        assert!(capped >= LONGEST_RETRY / 2 && capped <= LONGEST_RETRY);
    }
}
