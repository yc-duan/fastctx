//! Passes the earlier way, for a machine that asks for it
//! (`earlier-ways.json`, `passes_in_table`): each sort of pass is a job of
//! its name in the node's table of jobs (`fastctx_jobs`), each asking a row
//! written there, made by the jobs' runner.

use super::{Left, Pass};
use crate::Node;
use fastctx_jobs::{Job, Kind, Outcome, Taken};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// Asks for a pass now.
pub(super) fn ask(node: &Node, name: &'static str) {
    let job = Job { kind: name, key: "pass".into(), unit: "node".into(), payload: Vec::new() };
    let (database, jobs) = (node.database.clone(), node.durable_jobs.clone());
    fastctx_platform::task::spawn(async move {
        if database.write_relaxed(128, move |db| fastctx_jobs::submit(db, &job)).await.is_ok() {
            jobs.stir(name);
        }
    });
}

/// Names what makes a sort of pass, before the node's jobs start, and asks
/// for the first.
pub(super) fn register<F, Making>(node: &Arc<Node>, pass: Pass, make: F)
where
    F: Fn(Arc<Node>) -> Making + Send + Sync + 'static,
    Making: Future<Output = Left> + Send + 'static,
{
    let weak = Arc::downgrade(node);
    let (make, failures) = (Arc::new(make), Arc::new(AtomicU32::new(0)));
    let run = move |_: Taken| -> Pin<Box<dyn Future<Output = Outcome> + Send>> {
        let (node, make, failures) = (weak.upgrade(), make.clone(), failures.clone());
        Box::pin(async move {
            let Some(node) = node else { return Outcome::Failed("the node is stopping".into()) };
            match make(node).await {
                Left::Work => {
                    let failed = failures.fetch_add(1, Ordering::AcqRel).saturating_add(1);
                    Outcome::Again { after: fastctx_net::again::backoff(failed) }
                }
                Left::Nothing => {
                    failures.store(0, Ordering::Release);
                    match pass.rests {
                        Some(after) => Outcome::Again { after },
                        None => Outcome::Done,
                    }
                }
            }
        })
    };
    node.durable_jobs
        .register(Kind { name: pass.name, at_once: 1, within: pass.within, tries: 5, ready: None }, Arc::new(run));
    ask(node, pass.name);
}
