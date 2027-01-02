//! A private working directory is a projection of the account's existing
//! records. Only the organizer materializes every project. Other computers
//! follow the personal archive and projects they have actually opened.

mod access;
#[cfg(target_os = "linux")]
mod handoff;
#[cfg(target_os = "linux")]
pub(crate) use handoff::settled;
mod disk;
mod markdown;
mod paths;
mod queue;
mod recovery;
mod update;

pub(crate) use access::{after_write, lookup};
pub(super) use access::{describe, request};
pub(super) use paths::enabled;
pub(crate) use paths::prune;
pub(super) use queue::Copies;

use super::{Library, Node};
use fastctx_net::memories;
use fastctx_types::{
    account_records::{Request, Response},
    memories::{KIND, PERSONAL, Project, scope_key},
};
use std::sync::Arc;
use tokio::sync::watch;

/// Reuse the ordinary file intake cadence. Job completion just coalesces
/// another check and never waits for a directory download.
pub(crate) fn check(node: &Node, thorough: bool) {
    for library in node.memories.active() {
        library.files.check(thorough, None);
    }
}

async fn initialize(node: &Arc<Node>, library: &Arc<Library>) -> Result<(), String> {
    // Spread automatic reconnects. Foreground directory reads are independent.
    let jitter = fastctx_net::sign::random::<2>().map_or(0, |r| u64::from(u16::from_le_bytes(r)) % 1500);
    tokio::time::sleep(std::time::Duration::from_millis(jitter)).await;
    library.files.want(PERSONAL);
    let (n, l) = (node.clone(), library.clone());
    let existing = fastctx_platform::task::blocking(move || {
        let _held = n.replicas.state.publication.read();
        if !paths::enabled(&n, &l) {
            return Ok(Vec::new());
        }
        paths::existing(&paths::account(&n, &l)?)
    })
    .await
    .map_err(|e| e.to_string())?;
    let mut visible = existing.into_iter().filter(|key| scope_key(key)).collect::<std::collections::BTreeSet<_>>();
    visible.insert(PERSONAL.into());
    let request = Request::List { kind: KIND.into() };
    let Response::Listed { entries } = library.link.account_records(&library.account().account, request).await? else {
        return Err("missing memory catalogue".into());
    };
    let all = library.coordinator();
    for entry in entries.into_iter().filter(|m| !m.deleted && scope_key(&m.key)) {
        if visible.remove(&entry.key) || all || library.assigned(&entry.key) {
            library.files.initial(&entry.key, Some(entry.version));
        }
    }
    for key in visible {
        library.files.initial(&key, None);
    }
    Ok(())
}

fn scope(library: &Library, key: &str) -> Option<Option<Project>> {
    if key == PERSONAL {
        return Some(None);
    }
    let view = library.link.view();
    memories::projects(&view, &library.account().account).find(|p| p.id.as_str() == key).map(Some)
}

async fn follow(node: &Arc<Node>, library: &Arc<Library>) {
    if !paths::enabled(node, library) {
        return;
    }
    let mut retry = crate::again::Again::default();
    while let Err(error) = initialize(node, library).await {
        if !paths::enabled(node, library) {
            return;
        }
        node.log.line(format_args!("opening private memory folders: {error}"));
        tokio::time::sleep(retry.next()).await;
    }
    while paths::enabled(node, library) {
        let job = library.files.next().await;
        let Some(project) = scope(library, &job.key) else {
            library.files.forget(&job.key);
            crate::replicas::cleanup::schedule(node);
            continue;
        };
        let result = update::reconcile(node, library, &job, project.clone()).await;
        if let Err(error) = &result
            && library.files.valid(&job)
            && paths::enabled(node, library)
        {
            node.log.line(format_args!("updating memory folder {}: {error}", job.key));
        }
        if library.files.finish(&job, result.ok()) && paths::enabled(node, library) {
            for id in library.files.take_waiting(&job.key) {
                crate::context::invalidations::memory_files(node, &id);
            }
        }
        tokio::task::yield_now().await;
    }
}

/// One coalescing consumer per link. Withdrawal cancels pending downloads.
/// Every blocking publication rechecks the current grant under the replica lock.
pub(super) async fn serve(node: Arc<Node>, mut selected: watch::Receiver<Option<Arc<Library>>>) {
    loop {
        let current = selected.borrow_and_update().clone();
        if let Some(library) = current {
            tokio::select! {
                result=selected.changed()=>{if result.is_err(){return;} continue;},
                ()=follow(&node,&library)=>{}
            }
        }
        if selected.changed().await.is_err() {
            return;
        }
    }
}
