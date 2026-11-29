//! Passes: work the node makes over everything of one sort it keeps, such
//! as every receipt still to forward, again and again while a pass leaves
//! some undone. Each sort of pass is made by one task of its own, one pass
//! at a time: asked for while it waits to be made again, it is made now;
//! asked for while it is made, another follows. What a pass looks at stays
//! where it is kept.
//!
//! An asking is kept in memory alone. A pass is over what the node keeps
//! already, and a node that starts makes each sort's first pass by itself,
//! so nothing of an asking need outlive the process. Each asking was a job
//! in the node's records once: a pass asked for with every step of a turn
//! then made most of what the records' writer wrote.

mod earlier;

use crate::Node;
use fastctx_platform::readings::Timing;
use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// One sort of pass and how it is paced.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pass {
    /// The pass's name.
    pub name: &'static str,
    /// The longest one pass may take.
    pub within: Duration,
    /// How long after a pass that left nothing the next is made unasked;
    /// none where a pass is made only when asked for.
    pub rests: Option<Duration>,
    /// The least time from one pass's beginning to the next's: what is asked
    /// for many times a second is made this often, the first asking of a
    /// quiet while at once.
    pub apart: Duration,
}

/// What a pass left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    /// Nothing: the next pass is made when asked for, or after its rest.
    Nothing,
    /// Work it could not do now: it is made again at the pace of everything
    /// that is tried again (`fastctx_net::again`).
    Work,
}

/// How many passes in a row may overstay or stop on a fault before the sort
/// waits to be asked for again.
const TRIES: u32 = 5;

/// A sort of pass as its task sees it asked for.
struct Asked {
    wanted: AtomicBool,
    told: Notify,
}

/// The node's sorts of passes, each with the task that makes it.
#[derive(Default)]
pub(crate) struct Passes {
    asked: Mutex<HashMap<&'static str, Arc<Asked>>>,
    making: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl Drop for Passes {
    fn drop(&mut self) {
        for task in self.making.get_mut().drain(..) {
            task.abort();
        }
    }
}

/// Asks for a pass now.
pub(crate) fn ask(node: &Node, name: &'static str) {
    if node.earlier.passes_in_table() {
        return earlier::ask(node, name);
    }
    // One not named yet makes its first pass as it is named.
    if let Some(asked) = node.passes.asked.lock().get(name) {
        asked.wanted.store(true, Ordering::Release);
        asked.told.notify_one();
    }
}

/// Names what makes a sort of pass, and has its first made.
pub(crate) fn register<F, Making>(node: &Arc<Node>, pass: Pass, make: F)
where
    F: Fn(Arc<Node>) -> Making + Send + Sync + 'static,
    Making: Future<Output = Left> + Send + 'static,
{
    if node.earlier.passes_in_table() {
        return earlier::register(node, pass, make);
    }
    let asked = Arc::new(Asked { wanted: AtomicBool::new(true), told: Notify::new() });
    node.passes.asked.lock().insert(pass.name, asked.clone());
    // An earlier release kept each asking as a job of the pass's name: what
    // it left there is asked for no more.
    let database = node.database.clone();
    fastctx_platform::task::spawn(async move {
        let _ = database.write_relaxed(64, move |db| fastctx_jobs::retire(db, pass.name)).await;
    });
    let (weak, make) = (Arc::downgrade(node), Arc::new(make));
    let made: &'static Timing =
        fastctx_platform::readings::timing(Box::leak(format!("pass.made.{}", pass.name).into_boxed_str()));
    let task = fastctx_platform::lasting::spawn(move || {
        let (asked, weak, make) = (asked.clone(), weak.clone(), make.clone());
        async move {
            // Passes in a row that left work, and those that came to no end.
            let (mut left, mut failed) = (0_u32, 0_u32);
            // When the next pass is made unasked, and when the last began.
            let mut due: Option<Instant> = None;
            let mut began: Option<Instant> = None;
            loop {
                while !asked.wanted.swap(false, Ordering::AcqRel) {
                    match due {
                        Some(at) => {
                            if tokio::time::timeout_at(at.into(), asked.told.notified()).await.is_err() {
                                break;
                            }
                        }
                        None => asked.told.notified().await,
                    }
                }
                if let Some(since) = began
                    && let Some(wait) = pass.apart.checked_sub(since.elapsed())
                {
                    tokio::time::sleep(wait).await;
                    // What was asked for meanwhile is this pass's too.
                    asked.wanted.store(false, Ordering::Release);
                }
                let Some(node) = weak.upgrade() else { return };
                let start = Instant::now();
                began = Some(start);
                // A pass that panics came to no end, as one that overstays: the
                // sort is made again, and its task goes on.
                let making =
                    fastctx_platform::task::guarded(tokio::time::timeout(pass.within, make(node.clone()))).await;
                made.record(start.elapsed());
                let after = match making {
                    Ok(Ok(Left::Nothing)) => {
                        (left, failed) = (0, 0);
                        pass.rests
                    }
                    Ok(Ok(Left::Work)) => {
                        left = left.saturating_add(1);
                        failed = 0;
                        Some(fastctx_net::again::backoff(left))
                    }
                    ended => {
                        failed += 1;
                        match ended {
                            Err(fault) => node.log.line(format_args!("{} stopped on a fault: {fault}", pass.name)),
                            _ => node.log.line(format_args!("{} did not finish within {:?}", pass.name, pass.within)),
                        }
                        if failed >= TRIES {
                            node.log.line(format_args!("{} is set aside until it is asked for again", pass.name));
                            failed = 0;
                            None
                        } else {
                            Some(fastctx_net::again::backoff(failed + 1))
                        }
                    }
                };
                drop(node);
                due = after.map(|after| Instant::now() + after);
            }
        }
    });
    node.passes.making.lock().push(task);
}

/// Has each change of `changes` ask for a pass, once the changes have been
/// quiet for `settles`: what changes in bursts, as the ways to other
/// machines do, asks once.
pub(crate) fn follow(
    node: &Arc<Node>,
    name: &'static str,
    changes: tokio::sync::watch::Receiver<u64>,
    settles: Duration,
) {
    let weak = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let (mut changes, weak) = (changes.clone(), weak.clone());
        async move {
            while changes.changed().await.is_ok() {
                tokio::time::sleep(settles).await;
                changes.borrow_and_update();
                let Some(node) = weak.upgrade() else { return };
                ask(&node, name);
            }
        }
    });
}
