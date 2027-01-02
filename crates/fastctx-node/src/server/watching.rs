//! Local multiplexing retains the ordinary watch admission and routing for each
//! subscription. Per-subscription workers and flow windows isolate slow readers.

mod documents;
use crate::{Node, watch_tasks::Tasks};
use fastctx_net::{
    watch_flow::Flow,
    watch_ipc::{self, Output},
};
use fastctx_platform::ipc::{FrameReader, FrameWriter};
use fastctx_types::{
    ipc::{Failure, Peer},
    watching::local::{Command, Packet, Subscription},
};
use std::{
    collections::HashMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::{mpsc, watch};

struct Worker {
    request: Subscription,
    next: Arc<AtomicU64>,
    consumed: watch::Sender<Option<u64>>,
    input: mpsc::Sender<documents::Incoming>,
    task: tokio::task::AbortHandle,
}
struct Task(tokio::task::JoinHandle<io::Result<()>>);
impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) async fn serve(node: Arc<Node>, peer: Peer, mut reader: FrameReader, writer: FrameWriter) -> io::Result<()> {
    let (commands, mut incoming) = mpsc::channel(1);
    let _reader = Task(fastctx_platform::task::spawn(async move {
        loop {
            let command = watch_ipc::command(&mut reader).await;
            let end = !matches!(command, Ok(Some(_)));
            if commands.send(command).await.is_err() || end {
                return Ok(());
            }
        }
    }));
    let (output, queue) = mpsc::channel(watch_ipc::SUBSCRIPTIONS + 1);
    let mut writer = Task(fastctx_platform::task::spawn(watch_ipc::write(writer, queue)));
    let mut tasks = Tasks::default();
    let context = Context { node, peer, output };
    let mut workers = HashMap::<u64, Worker>::new();
    let mut latest = 0;
    let mut retiring = tokio::task::JoinSet::new();
    let mut views = context.node.views.subscribe();
    loop {
        tokio::select! {
            command = incoming.recv() => match command.unwrap_or(Ok(None))? {
                Some(watch_ipc::ReceivedCommand { command: Command::Subscribe { id, subscription }, memory }) => {
                    if id <= latest { return Err(io::Error::other("local watch subscription numbers must increase")); }
                    latest = id;
                    if workers.len() >= watch_ipc::SUBSCRIPTIONS || tasks.len() >= 2 * watch_ipc::SUBSCRIPTIONS || retiring.len() >= watch_ipc::SUBSCRIPTIONS {
                        return Err(io::Error::other("the local shared watch has reached its subscription limit"));
                    }
                    workers.insert(id, context.start(&mut tasks, id, *subscription, memory));
                }
                Some(watch_ipc::ReceivedCommand { command: Command::Unsubscribe { id }, .. }) => {
                    if let Some(worker) = workers.remove(&id) {
                        worker.task.abort();
                        let output = context.output.clone();
                        retiring.spawn(async move { watch_ipc::cancel(&output, id).await });
                    }
                }
                Some(watch_ipc::ReceivedCommand { command: Command::Consumed { id, number }, .. }) => {
                    if let Some(worker) = workers.get(&id) {
                        if number >= worker.next.load(Ordering::Relaxed) {
                            return Err(io::Error::other("the local watch acknowledged a packet not yet sent"));
                        }
                        worker.consumed.send_if_modified(|through| {
                            if through.is_none_or(|through| through < number) { *through = Some(number); true } else { false }
                        });
                    }
                }
                Some(watch_ipc::ReceivedCommand { command: Command::Composer { id, input }, memory }) => {
                    if let Some(worker) = workers.get(&id) {
                        if worker.request.documents.is_none() { return Err(io::Error::other("document input requires a native subscription")); }
                        if worker.input.try_send(documents::Incoming { input: *input, memory }).is_err() {
                            let worker = workers.remove(&id).expect("full document subscription");
                            worker.task.abort();
                            context.finish(&mut retiring,id,worker.next,Err(Failure::not_run("the document input queue is full")));
                        }
                    }
                }
                None => return Ok(()),
            },
            Some((id, result)) = tasks.next() => {
                if let Some(worker)=workers.remove(&id) {
                    context.finish(&mut retiring,id,worker.next,result);
                }
            }
            result = &mut writer.0 => return result.map_err(io::Error::other)?,
            Some(result) = retiring.join_next(), if !retiring.is_empty() => { result.map_err(io::Error::other)??; }
            changed = views.changed() => {
                if changed.is_err() { return Ok(()); }
                let refused: Vec<_> = workers.iter().filter_map(|(id, worker)| {
                    let result = watcher(&context.node, &context.peer, &worker.request)
                        .and_then(|_| crate::admission::local::admit(&context.node, &context.peer, &worker.request.call()));
                    result.err().filter(crate::obligations::permanent).map(|error| (*id, error))
                }).collect();
                for (id, error) in refused {
                    let worker = workers.remove(&id).expect("refused subscription");
                    worker.task.abort();
                    context.finish(&mut retiring,id,worker.next,Err(error));
                }
            }
        }
    }
}

struct Context {
    node: Arc<Node>,
    peer: Peer,
    output: mpsc::Sender<Output>,
}
impl Context {
    fn finish(
        &self,
        retiring: &mut tokio::task::JoinSet<io::Result<()>>,
        id: u64,
        next: Arc<AtomicU64>,
        result: Result<(), Failure>,
    ) {
        let output = self.output.clone();
        retiring.spawn(async move {
            if result.is_err() {
                watch_ipc::cancel(&output, id).await?;
            }
            watch_ipc::send(
                &output,
                Packet {
                    subscription: id,
                    number: next.fetch_add(1, Ordering::Relaxed),
                    result: result.map(|()| None),
                },
            )
            .await
        });
    }
    fn start(
        &self,
        tasks: &mut Tasks,
        id: u64,
        mut request: Subscription,
        memory: fastctx_net::reassembly::Reservation,
    ) -> Worker {
        let held = request.held.take();
        let retained = request.clone();
        request.held = held;
        let next = Arc::new(AtomicU64::new(0));
        let (consumed, acknowledgements) = watch::channel(None);
        let (node, peer, output, sequence) = (self.node.clone(), self.peer.clone(), self.output.clone(), next.clone());
        // Room for every change a client may have on its way at once (its
        // edits go one at a time for each document, its other changes at
        // most 128 together); each holds its own share of the node's memory
        // for input. A client past it has its subscription ended.
        let (input, incoming) = mpsc::channel(256);
        let task = tasks.start(id, async move {
            crate::gate_waits::asked(run(
                &node,
                &peer,
                id,
                request,
                memory,
                &sequence,
                &output,
                acknowledgements,
                incoming,
            ))
            .await
        });
        Worker { request: retained, next, consumed, input, task }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    node: &Arc<Node>,
    peer: &Peer,
    id: u64,
    mut request: Subscription,
    memory: fastctx_net::reassembly::Reservation,
    next: &AtomicU64,
    output: &mpsc::Sender<Output>,
    mut consumed: watch::Receiver<Option<u64>>,
    incoming: mpsc::Receiver<documents::Incoming>,
) -> Result<(), Failure> {
    if matches!(peer, Peer::Command { resident: None, session: None })
        && let Some(at) = &mut request.machine
    {
        *at = crate::relocation::destination(node, &fastctx_types::access::Acting::Here, &request.resident, at).await?;
    }
    let acting = crate::around::acting_of(node, &watcher(node, peer, &request)?);
    let held = request.held.take();
    // Building a cold history on disk can take longer than opening the
    // connection. It is cancellable by dropping this subscription.
    let within = if held.as_ref().is_some_and(|held| held.text_only) {
        std::time::Duration::from_secs(600)
    } else {
        watch_ipc::TIMEOUT
    };
    crate::admission::local::admit(node, peer, &request.call())?;
    let opening = async {
        if request.documents.is_some() {
            documents::open(node, peer, request, incoming).await
        } else if request.collaboration {
            crate::colleagues::live::watch(node, &acting, request.resident, request.machine).await
        } else {
            crate::talk::watch(
                node,
                &acting,
                request.resident,
                request.machine,
                request.composer,
                held,
                request.now,
                request.live_only,
                request.goal,
            )
            .await
        }
    };
    let mut watching = tokio::time::timeout(within, opening)
        .await
        .map_err(|_| Failure::new(format!("opening the local watch did not finish within {} s", within.as_secs())))??;
    drop(memory);
    let mut flow = Flow::default();
    loop {
        let piece = watching.recv().await.map_err(|e| Failure::new(e.to_string()))?;
        let Some(piece) = piece else {
            return Ok(());
        };
        let packet =
            Packet { subscription: id, number: next.fetch_add(1, Ordering::Relaxed), result: Ok(Some(piece?)) };
        let bytes = fastctx_net::watch_queue::size(&packet);
        flow.ready(bytes, &mut consumed).await?;
        let number = packet.number;
        watch_ipc::send_sized(output, packet, bytes).await.map_err(|e| Failure::new(e.to_string()))?;
        flow.sent(number, bytes);
    }
}

/// Who may hold `request`: a conversation's history and what it does, or
/// its colleagues, where that conversation may be acted on; its shared
/// draft by the person at a screen alone.
fn watcher(
    node: &Node,
    peer: &fastctx_types::ipc::Peer,
    request: &Subscription,
) -> Result<crate::town::caller::Caller, Failure> {
    use crate::town::voice::{Of, may};
    let of = if request.documents.is_some() || request.composer.is_some() {
        Of::Person("a conversation's shared draft is typed by a person")
    } else {
        Of::Conversation { resident: &request.resident, machine: request.machine.as_ref() }
    };
    may(node, peer, of)
}
