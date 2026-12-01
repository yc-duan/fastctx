//! One admission budget for all conversation gates of an external request.
//! Host reports and durable background work have no admission deadline.

use std::future::Future;
use std::panic::Location;
use std::time::Duration;

use fastctx_platform::doing::{Busy, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use tokio::time::Instant;

use crate::Node;

const ASKED_WAITS: Duration = Duration::from_secs(30);

tokio::task_local! {
    static DEADLINE: Option<Instant>;
}

/// Starts an admission budget, preserving an enclosing request or internal scope.
/// Only gate acquisition observes it; mutations already started finish normally.
pub(crate) fn asked<F: Future>(work: F) -> impl Future<Output = F::Output> {
    asked_since(Instant::now(), work)
}

pub(crate) fn asked_since<F: Future>(began: Instant, work: F) -> impl Future<Output = F::Output> {
    let deadline = DEADLINE.try_with(|deadline| *deadline).unwrap_or_else(|_| Some(began + ASKED_WAITS));
    DEADLINE.scope(deadline, Box::pin(work))
}

/// Runs already accepted work without borrowing the request's admission budget.
pub(crate) fn internal<F: Future>(work: F) -> impl Future<Output = F::Output> {
    DEADLINE.scope(None, Box::pin(work))
}

/// The admission budget this task runs under, if it runs under one, for
/// work it hands to another task (`carry`).
pub(crate) fn carried() -> Option<Option<Instant>> {
    DEADLINE.try_with(|deadline| *deadline).ok()
}

/// Runs `work` under the budget `carried` took, if it took one.
pub(crate) async fn carry<F: Future>(carried: Option<Option<Instant>>, work: F) -> F::Output {
    match carried {
        Some(deadline) => DEADLINE.scope(deadline, work).await,
        None => work.await,
    }
}

pub(crate) fn remaining() -> Option<Duration> {
    DEADLINE.try_with(|deadline| deadline.map(|until| until.saturating_duration_since(Instant::now()))).ok().flatten()
}

// The gates are taken where the caller asks for them: a holder that says
// nothing it does is told by that place (`fastctx_platform::doing`).

#[track_caller]
pub(crate) fn action<'a>(
    node: &Node,
    id: &ResidentId,
    gate: &'a Mutex<()>,
) -> impl Future<Output = Result<MutexGuard<'a, ()>, Failure>> {
    let at = Location::caller();
    async move {
        match remaining() {
            Some(within) if within.is_zero() => Err(told(node, id, Busy { doing: None })),
            Some(within) => gate.lock_within_at(within, at).await.map_err(|busy| told(node, id, busy)),
            None => Ok(gate.lock_at(at).await),
        }
    }
}

#[track_caller]
pub(crate) fn shared<'a>(
    node: &Node,
    id: &ResidentId,
    gate: &'a RwLock<()>,
) -> impl Future<Output = Result<RwLockReadGuard<'a, ()>, Failure>> {
    let at = Location::caller();
    async move {
        match remaining() {
            Some(within) if within.is_zero() => Err(told(node, id, Busy { doing: None })),
            Some(within) => gate.read_within_at(within, at).await.map_err(|busy| told(node, id, busy)),
            None => Ok(gate.read_at(at).await),
        }
    }
}

/// Keeps a shared gate owned by work that must survive cancellation of its waiter.
#[track_caller]
pub(crate) fn shared_owned(
    node: &Node,
    id: &ResidentId,
    gate: &RwLock<()>,
) -> impl Future<Output = Result<fastctx_platform::doing::OwnedRwLockReadGuard<()>, Failure>> {
    let at = Location::caller();
    async move {
        match remaining() {
            Some(within) if within.is_zero() => Err(told(node, id, Busy { doing: None })),
            Some(within) => tokio::time::timeout(within, gate.read_owned_at(at))
                .await
                .map_err(|_| told(node, id, Busy { doing: None })),
            None => Ok(gate.read_owned_at(at).await),
        }
    }
}

#[track_caller]
pub(crate) fn alone<'a>(
    node: &Node,
    id: &ResidentId,
    gate: &'a RwLock<()>,
) -> impl Future<Output = Result<RwLockWriteGuard<'a, ()>, Failure>> {
    let at = Location::caller();
    async move {
        match remaining() {
            Some(within) if within.is_zero() => Err(told(node, id, Busy { doing: None })),
            Some(within) => gate.write_within_at(within, at).await.map_err(|busy| told(node, id, busy)),
            None => Ok(gate.write_at(at).await),
        }
    }
}

/// Keeps exclusive lifecycle ownership with work after its waiter is cancelled.
#[track_caller]
pub(crate) fn alone_owned(
    node: &Node,
    id: &ResidentId,
    gate: &RwLock<()>,
) -> impl Future<Output = Result<fastctx_platform::doing::OwnedRwLockWriteGuard<()>, Failure>> {
    let at = Location::caller();
    async move {
        match remaining() {
            Some(within) if within.is_zero() => Err(told(node, id, Busy { doing: None })),
            Some(within) => tokio::time::timeout(within, gate.write_owned_at(at))
                .await
                .map_err(|_| told(node, id, Busy { doing: None })),
            None => Ok(gate.write_owned_at(at).await),
        }
    }
}

fn told(node: &Node, id: &ResidentId, busy: Busy) -> Failure {
    if node.residents.is_deleting(id) {
        return Failure::new(format!("{id} is being deleted"));
    }
    // What its reconciler keeps as under way says what it waited for.
    if let Some(doing) = crate::reconciler::life_under_way(node, id) {
        return Failure::new(format!("{id} is busy {doing}; try again in a moment"));
    }
    Failure::new(match busy.doing {
        Some(doing) => format!("{id} is busy ({doing}); try again in a moment"),
        None => format!("{id} is busy; try again in a moment"),
    })
}
