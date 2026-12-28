//! Coalesce a remote foreground command's initial status with its first
//! progress. No timer delays an answer: quick completions, a wait ending
//! and new words all flush immediately. The journal and end watcher are
//! live from registration, even if the caller disappears.

use crate::Node;
use fastctx_types::ipc::Failure;
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::{task::JoinHandle, time::Instant};

const INITIAL: Duration = Duration::from_millis(350);

pub(super) struct First {
    due: Option<Instant>,
    running: Option<JoinHandle<io::Result<()>>>,
}

impl First {
    pub(super) fn new(coalesce: bool) -> Self {
        Self { due: coalesce.then(|| Instant::now() + INITIAL), running: None }
    }

    pub(super) fn waiting(&self) -> bool {
        self.due.is_some()
    }

    pub(super) async fn due(&self) {
        if let Some(when) = self.due {
            tokio::time::sleep_until(when).await;
        }
    }

    pub(super) fn start(&mut self, node: &Arc<Node>, path: &Path) {
        if self.due.take().is_none() {
            return;
        }
        let (working, record) = (node.clone(), path.to_path_buf());
        self.running = Some(fastctx_platform::task::spawn_blocking(move || {
            let _files = working.job_files.hold(&record).ok_or_else(crate::job_reader::gone)?;
            crate::run_facts::update_job(&working, &record)
        }));
    }

    pub(super) async fn finish(mut self, node: &Arc<Node>, path: &Path) -> Result<(), Failure> {
        self.start(node, path);
        if let Some(running) = self.running {
            running
                .await
                .map_err(io::Error::other)
                .and_then(|result| result)
                .map_err(|error| super::failure("updating call facts", error))?;
        }
        Ok(())
    }
}
