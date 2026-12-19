//! A turn can end before the handover of its input releases speech.
//! Waiting for that handover must not occupy a reporting slot for
//! unrelated conversations. Settlement has a separate bounded budget,
//! acquired only after speech, and never needs the reporting budget.

use crate::{Node, residents::speaking::Held};
use fastctx_types::ResidentId;
use std::{
    io,
    sync::{Arc, LazyLock},
};
use tokio::sync::{Semaphore, SemaphorePermit};

pub(super) type Slot = SemaphorePermit<'static>;

fn capacity() -> Semaphore {
    Semaphore::new(std::thread::available_parallelism().map_or(2, usize::from).clamp(2, 8))
}

pub(super) async fn report() -> io::Result<Slot> {
    static REPORTS: LazyLock<Semaphore> = LazyLock::new(capacity);
    REPORTS.acquire().await.map_err(io::Error::other)
}

pub(super) async fn settle(node: &Node, id: &ResidentId, report: Slot) -> io::Result<(Arc<Held>, Slot)> {
    static SETTLEMENTS: LazyLock<Semaphore> = LazyLock::new(capacity);
    drop(report);
    let speech = node.residents.speaking(id).ok_or_else(|| super::deleted(id))?;
    let held = speech.lock().await;
    let slot = SETTLEMENTS.acquire().await.map_err(io::Error::other)?;
    Ok((held, slot))
}
