//! Several observers see the same job finish. A single pass collects the
//! changes for the foreground reply, the supervisor and the exit watcher.
//! The job's start time disambiguates reuse of a short job id.

use super::{Repairs, intake, sync};
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::run::JobRecord;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::OnceCell;

struct Completion {
    path: PathBuf,
    started: jiff::Timestamp,
    scanned: Arc<OnceCell<()>>,
}

#[derive(Default)]
pub(crate) struct Passes {
    starts: Repairs,
    recent: Mutex<VecDeque<Completion>>,
}

impl Passes {
    fn completion(&self, path: &Path, job: &JobRecord) -> Arc<OnceCell<()>> {
        let mut recent = self.recent.lock();
        if let Some(found) = recent.iter().rev().find(|item| item.started == job.started_at && item.path == path) {
            return found.scanned.clone();
        }
        // Eviction can only cause an extra look for a late observer.
        if recent.len() >= 256 {
            recent.pop_front();
        }
        let scanned = Arc::new(OnceCell::new());
        recent.push_back(Completion { path: path.into(), started: job.started_at, scanned: scanned.clone() });
        scanned
    }
}

/// Concurrent starts can share a local scan that began after their request.
pub(crate) async fn starting(node: &Arc<Node>) {
    sync::standalone(node).await;
    if let Err(error) = node.replicas.commands.starts.run(|| intake::at_start(node)).await {
        node.log.line(format_args!("checking working copies before a job: {error}"));
    }
}

async fn collect(node: &Arc<Node>) {
    sync::standalone(node).await;
    intake::at_end(node).await;
}

pub(crate) async fn answering(node: &Arc<Node>, path: &Path, job: &JobRecord) {
    if job.end.is_some() {
        node.replicas.commands.completion(path, job).get_or_init(|| collect(node)).await;
    } else {
        // The shell or its children can still write after this reply.
        collect(node).await;
    }
}
