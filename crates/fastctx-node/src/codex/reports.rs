//! A small handoff queue separates host callbacks from persistence. Durable
//! bodies leave memory after insertion; live-only reports retain their order
//! relative to the latest committed durable position without being persisted.

mod batch;

use super::{HostEvent, Node, report_store};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::Arc,
};

#[derive(Default)]
pub(super) struct State {
    pub queues: HashMap<String, Queue>,
}
#[derive(Default)]
pub(super) struct Queue {
    incoming: VecDeque<(String, HostEvent)>,
    live: VecDeque<(u64, String, HostEvent)>,
    tail: Option<u64>,
    /// Last durable position removed by this thread's consumer. Before
    /// initialization the queue has no knowledge of its previous process.
    acknowledged: u64,
    applied: Option<Selected>,
    scheduled: bool,
    flushing: bool,
}
impl Queue {
    fn has_stored(&self) -> bool {
        self.tail.is_none_or(|end| end > self.acknowledged)
    }

    fn occupied(&self) -> bool {
        !self.incoming.is_empty() || !self.live.is_empty() || self.applied.is_some()
    }
}

#[derive(Clone)]
pub(super) enum Identity {
    Stored(u64),
    Recorded(u64),
    Live(String),
}
#[derive(Clone)]
pub(super) struct Selected {
    identity: Identity,
    pub event: HostEvent,
    pub applied: bool,
}
impl Selected {
    pub async fn apply(
        &mut self,
        node: &Arc<Node>,
        id: &fastctx_types::ResidentId,
        thread: &str,
        events: Vec<fastctx_types::session::SessionEvent>,
    ) -> io::Result<()> {
        // One host report may expand to several events. Only its final
        // event can retire it.
        let mut events = events.into_iter();
        while let Some(event) = events.next() {
            if let Identity::Stored(position) = self.identity
                && events.len() == 0
            {
                let receipt = report_store::Receipt::new(thread, position);
                if crate::turns::apply_report(node, id, event, Some(receipt)).await? {
                    self.identity = Identity::Recorded(position);
                }
            } else {
                crate::turns::apply(node, id, event).await?;
            }
        }
        Ok(())
    }
}

pub(super) enum Next {
    Event(Box<Selected>),
    More,
    Empty,
}

pub(super) fn push(node: &Arc<Node>, thread: String, event: HostEvent) -> (bool, bool) {
    let mut state = node.unclaimed.state.lock();
    let claimed = node.residents.resident_of_thread(&thread).is_some();
    if let HostEvent::Synchronized { done, .. } = &event {
        let queue = state.queues.get(&thread);
        if !claimed || queue.is_some_and(|q| !q.occupied() && !q.has_stored()) {
            if let Some(answer) = done.lock().take() {
                let result = if queue.is_some_and(Queue::occupied) {
                    Err("the Codex thread is not claimed yet".into())
                } else {
                    Ok(())
                };
                let _ = answer.send(result);
            }
            return (false, false);
        }
    }
    if !claimed {
        if *node.unclaimed.starting.lock() > 0 && super::durable(&event) {
            state
                .queues
                .entry(thread)
                .or_default()
                .incoming
                .push_back((crate::speech::new_id("host-report").to_string(), event.clone()));
        }
        node.codex.acknowledge(&event);
        node.handoff.changed();
        return (false, false);
    }
    let queue = state.queues.entry(thread).or_default();
    let id = crate::speech::new_id("host-report").to_string();
    let start = !queue.scheduled;
    queue.scheduled = true;
    // With no pending append, the existing tail orders this event. A
    // stream of live deltas need not submit any work to the disk pool.
    if let Some(tail) = queue.tail
        && queue.incoming.is_empty()
        && !super::durable(&event)
    {
        queue.live.push_back((tail, id, event));
        return (false, start);
    }
    queue.incoming.push_back((id, event));
    let flush = !queue.flushing;
    queue.flushing = true;
    (flush, start)
}
pub(super) async fn persist(node: Arc<Node>, thread: String) {
    loop {
        if node.residents.resident_of_thread(&thread).is_none() {
            if let Some(queue) = node.unclaimed.state.lock().queues.get_mut(&thread) {
                queue.flushing = false;
            }
            return;
        }
        let result = flush(&node, &thread).await;
        let done = {
            let mut state = node.unclaimed.state.lock();
            let Some(queue) = state.queues.get_mut(&thread) else { return };
            let done = result.is_err() || queue.incoming.is_empty();
            if done {
                queue.flushing = false;
            }
            done
        };
        if let Err(error) = result {
            node.log.line(format_args!("retaining host reports for {thread}: {error}"));
            return;
        }
        if done {
            return;
        }
        tokio::task::yield_now().await;
    }
}
fn persisting(node: &Node, thread: &str) -> crate::leases::Lease<String, tokio::sync::Mutex<()>> {
    node.unclaimed.persisting.get_or_insert_with(&thread.to_string(), || tokio::sync::Mutex::new(()))
}
async fn local<T: Send + 'static>(action: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> {
    fastctx_platform::task::spawn_blocking(action).await.map_err(io::Error::other)?
}
/// Flush only the finite prefix present on entry, so a continuous host cannot
/// keep an already committed report waiting for the incoming stream to stop.
pub(super) async fn flush(node: &Arc<Node>, thread: &str) -> io::Result<()> {
    if node.residents.resident_of_thread(thread).is_none() {
        return Ok(());
    }
    let gate = persisting(node, thread);
    let _persisting = gate.lock().await;
    let (initialize, fence) = {
        let mut state = node.unclaimed.state.lock();
        let queue = state.queues.entry(thread.to_string()).or_default();
        (queue.tail.is_none(), queue.incoming.back().map(|(id, _)| id.clone()))
    };
    if initialize {
        let (reading, name) = (node.clone(), thread.to_string());
        let tail = local(move || report_store::latest(&reading, &name)).await?;
        let mut state = node.unclaimed.state.lock();
        let Some(queue) = state.queues.get_mut(thread) else { return Ok(()) };
        queue.tail = Some(tail);
    }
    let Some(fence) = fence else { return Ok(()) };
    loop {
        let (reading, name, through) = (node.clone(), thread.to_string(), fence.clone());
        let (selected, positions) = local(move || {
            let batch::Batch { items, reports } = batch::Batch::take(
                |index| {
                    reading
                        .unclaimed
                        .state
                        .lock()
                        .queues
                        .get(&name)
                        .and_then(|queue| queue.incoming.get(index))
                        .cloned()
                },
                &through,
            )?;
            let positions =
                if reports.is_empty() { Vec::new() } else { report_store::append(&reading, &name, reports)? };
            Ok((items, positions))
        })
        .await?;
        if selected.is_empty() {
            return Ok(());
        }
        let mut positions = positions.into_iter();
        let mut state = node.unclaimed.state.lock();
        let Some(queue) = state.queues.get_mut(thread) else { return Ok(()) };
        for (id, event, durable) in selected {
            if queue.incoming.front().is_none_or(|(key, _)| *key != id) {
                return Err(io::Error::other("host handoff order changed"));
            }
            if durable {
                queue.tail = Some(positions.next().expect("committed report position"));
            } else {
                queue.live.push_back((queue.tail.expect("initialized queue"), id.clone(), event));
            }
            queue.incoming.pop_front();
            if id == fence {
                return Ok(());
            }
        }
    }
}

pub(super) async fn next(node: &Arc<Node>, thread: &str) -> io::Result<Next> {
    let gate = persisting(node, thread);
    let _persisting = gate.lock().await;
    let has_stored = {
        let state = node.unclaimed.state.lock();
        let queue = state.queues.get(thread);
        if let Some(applied) = queue.and_then(|q| q.applied.clone()) {
            return Ok(Next::Event(Box::new(applied)));
        }
        queue.is_none_or(Queue::has_stored)
    };
    // Only flush appends, under this same gate. Once the last position
    // has been acknowledged, live events need no further database read.
    let stored = if has_stored {
        let (reading, name) = (node.clone(), thread.to_string());
        local(move || report_store::first(&reading, &name)).await?
    } else {
        None
    };
    let mut state = node.unclaimed.state.lock();
    let queue = state.queues.entry(thread.to_string()).or_default();
    if let Some((after, id, event)) = queue.live.front()
        && stored.as_ref().is_none_or(|(position, _)| position > after)
    {
        return Ok(Next::Event(Box::new(Selected {
            identity: Identity::Live(id.clone()),
            event: event.clone(),
            applied: false,
        })));
    }
    if let Some((position, event)) = stored {
        return Ok(Next::Event(Box::new(Selected { identity: Identity::Stored(position), event, applied: false })));
    }
    if !queue.incoming.is_empty() {
        return Ok(Next::More);
    }
    queue.scheduled = false;
    Ok(Next::Empty)
}
pub(super) fn applied(node: &Node, thread: &str, selected: &Selected) {
    if let Some(queue) = node.unclaimed.state.lock().queues.get_mut(thread) {
        let mut selected = selected.clone();
        selected.applied = true;
        queue.applied = Some(selected);
    }
}
pub(super) async fn acknowledge(node: &Arc<Node>, thread: &str, selected: &Selected) -> io::Result<()> {
    if let Identity::Stored(position) = selected.identity {
        let (writing, name) = (node.clone(), thread.to_string());
        local(move || report_store::acknowledge(&writing, &name, position)).await?;
    }
    let mut state = node.unclaimed.state.lock();
    if let Some(queue) = state.queues.get_mut(thread) {
        if let Identity::Live(ref id) = selected.identity {
            if queue.live.front().is_none_or(|(_, key, _)| key != id) {
                return Err(io::Error::other("live host report order changed"));
            }
            queue.live.pop_front();
        }
        if let Identity::Stored(position) | Identity::Recorded(position) = selected.identity {
            queue.acknowledged = position;
        }
        queue.applied = None;
    }
    Ok(())
}
pub(super) fn failed(node: &Node, thread: &str) {
    if let Some(queue) = node.unclaimed.state.lock().queues.get_mut(thread) {
        queue.scheduled = false;
        // Do not take items out of a prefix being persisted. Failed
        // barriers become no-ops if the thread later recovers.
        for event in queue.incoming.iter().map(|(_, e)| e).chain(queue.live.iter().map(|(_, _, e)| e)) {
            if let HostEvent::Synchronized { done, .. } = event
                && let Some(answer) = done.lock().take()
            {
                let _ = answer.send(Err("some Codex events could not be applied; see the node log".into()));
            }
        }
    }
}

/// An unknown thread can have reports from the previous process. An
/// initialized queue knows every append made under its persistence lock.
pub(super) fn needs_replay(node: &Node, thread: &str) -> bool {
    node.unclaimed.state.lock().queues.get(thread).is_none_or(|q| q.occupied() || q.has_stored())
}

pub(super) fn pending(node: &Node, thread: &str) -> bool {
    node.unclaimed.state.lock().queues.get(thread).is_some_and(Queue::occupied)
}
