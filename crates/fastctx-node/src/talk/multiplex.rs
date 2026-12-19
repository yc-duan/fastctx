//! One device/account connection carries independently authorized subscriptions.
//! Each producer has one bounded packet in flight; the writer rotates byte chunks.

mod input;

use super::{Opening, Told, opening};
use crate::{Node, watch_tasks::Tasks};
use fastctx_net::{
    data::Stream,
    link::{Caller, Link},
    watch_mux::{self, Output},
};
use fastctx_types::{
    ipc::Failure,
    remote::RemoteReply,
    watching::{Command, Event, Packet, Subscription},
};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

struct Worker {
    subscription: Subscription,
    next: Arc<AtomicU64>,
    consumed: tokio::sync::watch::Sender<Option<u64>>,
    task: tokio::task::AbortHandle,
    input: mpsc::Sender<input::Incoming>,
    _alive: tokio::sync::watch::Sender<()>,
}
struct Writer(tokio::task::JoinHandle<Result<(), String>>);
impl Drop for Writer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) async fn serve(
    node: Arc<Node>,
    link: Arc<Link>,
    caller: Caller,
    initial: Subscription,
    watch: u64,
    stream: Stream,
) -> Result<RemoteReply, Failure> {
    let (mut reader, writer) = stream.split();
    let (commands, mut receive) = mpsc::channel(1);
    let _reading = Writer(fastctx_platform::task::spawn(async move {
        loop {
            let command = watch_mux::commands::receive(&mut reader).await;
            let end = !matches!(command, Ok(Some(_)));
            if commands.send(command).await.is_err() || end {
                return Ok(());
            }
        }
    }));
    let (output, queue) = mpsc::channel(watch_mux::SUBSCRIPTIONS + 1);
    let mut writer = Writer(fastctx_platform::task::spawn(watch_mux::write(writer, queue)));
    send(
        &link,
        &output,
        Packet {
            watch,
            subscription: 0,
            number: 0,
            event: Event::Ready { version: watch_mux::VERSION, subscriptions: watch_mux::SUBSCRIPTIONS },
        },
    )
    .await?;
    let mut tasks = Tasks::default();
    let mut workers = HashMap::<u64, Worker>::new();
    let context = Context { node, link, caller, watch, output };
    workers.insert(1, context.start(&mut tasks, 1, initial, None));
    let mut latest = 1;
    let mut views = context.node.views.subscribe();
    let mut retiring = tokio::task::JoinSet::new();
    let started = std::time::Instant::now();
    let mut idle = None;
    let served = async { loop {
        // The control reply can overtake the last End on its data stream.
        // Let the reader close the stream after receiving that packet. A
        // peer that does neither that nor subscribe again cannot pin it.
        if workers.is_empty() && retiring.is_empty() {
            idle.get_or_insert_with(|| tokio::time::Instant::now() + Duration::from_secs(30));
        } else {
            idle = None;
        }
        tokio::select! {
            () = async { tokio::time::sleep_until(idle.expect("idle watch")).await }, if idle.is_some() => return Ok(RemoteReply::Watched),
            command = receive.recv() => match command.unwrap_or(Ok(None)).map_err(Failure::new)? {
                Some(watch_mux::commands::ReceivedCommand { command: Command::Subscribe { id, subscription }, memory }) => {
                    if id <= latest { return Err(Failure::new("watch subscription numbers must increase")); }
                    latest = id;
                    if workers.len() >= watch_mux::SUBSCRIPTIONS || tasks.len() >= 2 * watch_mux::SUBSCRIPTIONS || retiring.len() >= watch_mux::SUBSCRIPTIONS {
                        return Err(Failure::new("the shared watch has reached its subscription limit"));
                    }
                    workers.insert(id, context.start(&mut tasks, id, *subscription, Some(memory)));
                }
                Some(watch_mux::commands::ReceivedCommand { command: Command::Unsubscribe { id }, .. }) => {
                    if let Some(worker) = workers.remove(&id) {
                        if worker.subscription.collaboration.is_some() {
                            context.node.log.line(format_args!(
                                "{} stopped following {}'s collaboration on watch {watch}: it was cancelled",
                                context.caller.machine, worker.subscription.resident
                            ));
                        }
                        worker.task.abort();
                        let output = context.output.clone();
                        retiring.spawn(async move { cancel(&output, id).await });
                    }
                }
                Some(watch_mux::commands::ReceivedCommand { command: Command::Consumed { id, number }, .. }) => {
                    if let Some(worker) = workers.get(&id) {
                        if number >= worker.next.load(Ordering::Relaxed) { return Err(Failure::new("the watch acknowledged a packet not yet sent")); }
                        worker.consumed.send_if_modified(|through| {
                            if through.is_none_or(|through| through < number) { *through = Some(number); true } else { false }
                        });
                    }
                }
                Some(watch_mux::commands::ReceivedCommand { command: Command::Composer { id, input }, memory }) => {
                    if let Some(worker) = workers.get(&id) {
                        let incoming = input::Incoming { input: *input, memory, received: tokio::time::Instant::now() };
                        if worker.subscription.documents.is_none() || worker.input.try_send(incoming).is_err() {
                            let worker = workers.remove(&id).expect("the document subscription exists");
                            worker.task.abort();
                            context.finish(&mut retiring,id,worker.next,Some(Failure::new("the document input queue is full or unavailable")));
                        }
                    }
                }
                None => return Ok(RemoteReply::Watched),
            },
            Some((id, result)) = tasks.next() => {
                if let Some(worker)=workers.remove(&id) {
                    context.finish(&mut retiring,id,worker.next,result.err());
                }
            }
            result = &mut writer.0 => {
                return Err(Failure::new(match result { Ok(Ok(())) => "the shared watch writer ended".into(), Ok(Err(e)) => e, Err(e) => e.to_string() }));
            }
            Some(result) = retiring.join_next(), if !retiring.is_empty() => { result.map_err(|e| Failure::new(e.to_string()))??; }
            changed = views.changed() => {
                if changed.is_err() { return Ok(RemoteReply::Watched); }
                let mut refused = Vec::new();
                for (id, worker) in &workers {
                    if let Err(failure) = crate::admission::admit(&context.node, &context.link, &context.caller, &worker.subscription.call(watch, false))
                        && crate::obligations::permanent(&failure) {
                        refused.push((*id, failure));
                    }
                }
                for (id, failure) in refused {
                    let worker = workers.remove(&id).expect("refused subscription");
                    worker.task.abort();
                    context.finish(&mut retiring,id,worker.next,Some(failure));
                }
            }
        }
    } }
    .await;
    // Why the collaborations it followed stopped being followed, where it
    // still followed some: a closed connection, or what failed.
    let following: Vec<String> = workers
        .values()
        .filter(|worker| worker.subscription.collaboration.is_some())
        .map(|worker| worker.subscription.resident.to_string())
        .collect();
    if !following.is_empty() {
        let why = match &served {
            Ok(_) => "its connection closed".to_string(),
            Err(failure) => failure.message.clone(),
        };
        context.node.log.line(format_args!(
            "watch {watch} from {} ended after {}, following the collaboration of {}: {why}",
            context.caller.machine,
            crate::talk::lasted(started),
            following.join(", ")
        ));
    }
    served
}

struct Context {
    node: Arc<Node>,
    link: Arc<Link>,
    caller: Caller,
    watch: u64,
    output: mpsc::Sender<Output>,
}
impl Context {
    fn finish(
        &self,
        retiring: &mut tokio::task::JoinSet<Result<(), Failure>>,
        id: u64,
        next: Arc<AtomicU64>,
        failure: Option<Failure>,
    ) {
        let (link, output, watch) = (self.link.clone(), self.output.clone(), self.watch);
        retiring.spawn(async move {
            if failure.is_some() {
                cancel(&output, id).await?;
            }
            send(
                &link,
                &output,
                Packet {
                    watch,
                    subscription: id,
                    number: next.fetch_add(1, Ordering::Relaxed),
                    event: Event::End { failure },
                },
            )
            .await
        });
    }
    fn start(
        &self,
        tasks: &mut Tasks,
        id: u64,
        mut subscription: Subscription,
        memory: Option<fastctx_net::reassembly::Reservation>,
    ) -> Worker {
        let next = Arc::new(AtomicU64::new(0));
        let (node, link, caller, watch, output) =
            (self.node.clone(), self.link.clone(), self.caller.clone(), self.watch, self.output.clone());
        let mut request = subscription.clone();
        request.held = subscription.held.take();
        let sequence = next.clone();
        let (consumed, mut acknowledgements) = tokio::sync::watch::channel(None);
        let (input, incoming) = mpsc::channel(1);
        let (alive, closed) = tokio::sync::watch::channel(());
        let task = tasks.start(id, async move {
            crate::gate_waits::asked(run(
                &node,
                &link,
                &caller,
                watch,
                id,
                request,
                memory,
                &sequence,
                &output,
                &mut acknowledgements,
                incoming,
                closed,
            ))
            .await
        });
        Worker { subscription, next, consumed, task, input, _alive: alive }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    node: &Arc<Node>,
    link: &Arc<Link>,
    caller: &Caller,
    watch: u64,
    id: u64,
    mut request: Subscription,
    memory: Option<fastctx_net::reassembly::Reservation>,
    next: &AtomicU64,
    output: &mpsc::Sender<Output>,
    consumed: &mut tokio::sync::watch::Receiver<Option<u64>>,
    mut incoming: mpsc::Receiver<input::Incoming>,
    closed: tokio::sync::watch::Receiver<()>,
) -> Result<(), Failure> {
    let call = request.call(watch, false);
    let asker = crate::admission::admit(node, link, caller, &call)?;
    let mut admission = fastctx_net::link::admission::Request::call(
        caller.machine.clone(),
        caller.account.clone(),
        tokio::time::Instant::now(),
        &call,
        &node.machine(),
    );
    // Only preparing what it is first told takes a read slot, a shared
    // input's too: the draft's slots are for changes to the draft. A quiet
    // live subscription never occupies execution capacity, and its bounded
    // queue is independent.
    admission.pool = fastctx_types::contract::Pool::Short;
    admission.kind = if request.composer.is_some() { "opening the shared input" } else { "opening a watch" }.into();
    drop(call);
    // Told it is open before the slot is taken, so no slot waits on the line.
    let mut flow = Flow::default();
    flow.deliver(
        link,
        output,
        Packet { watch, subscription: id, number: next.fetch_add(1, Ordering::Relaxed), event: Event::Opened },
        consumed,
    )
    .await?;
    let permit = crate::intake::take(node, link.hub().clone(), admission).await?;
    permit.started();
    if let Some(follow) = request.collaboration {
        let acting = fastctx_types::access::Acting::one(asker.hub.clone(), asker.account.clone());
        let mut following = crate::colleagues::live::follow(node, &request.resident, None, follow, &acting);
        drop(memory);
        // The opening holds its slot until the first tree is told.
        let mut permit = Some(permit);
        loop {
            let (version, tree) = match crate::colleagues::live::next(&mut following).await {
                Some(told) => told?,
                None => return Ok(()),
            };
            drop(permit.take());
            let watched = fastctx_types::session::Watched::Collaboration { version, tree: Box::new(tree) };
            flow.deliver(
                link,
                output,
                Packet {
                    watch,
                    subscription: id,
                    number: next.fetch_add(1, Ordering::Relaxed),
                    event: Event::Piece { watched: Box::new(watched) },
                },
                consumed,
            )
            .await?;
        }
    }
    if let Some(subscription) = request.documents.take() {
        if request.goal {
            return Err(Failure::not_run("goal observations do not accept document updates"));
        }
        let name = request
            .composer
            .take()
            .ok_or_else(|| Failure::not_run("document synchronization requires a composer watch identity"))?;
        let mut documents = crate::composer::watch_documents(node, &request.resident, name, subscription).await?;
        drop(memory);
        drop(permit);
        let mut updating: Option<tokio::task::JoinHandle<fastctx_types::composer::sync::Frame>> = None;
        loop {
            let frame = tokio::select! {
                frame = documents.next() => match frame? { Some(frame) => frame, None => return Ok(()) },
                Some(input) = incoming.recv(), if updating.is_none() => {
                    updating = Some(fastctx_platform::task::spawn(input::run(node.clone(), link.clone(), caller.clone(), request.resident.clone(), input, closed.clone())));
                    continue;
                }
                result = async { match updating.as_mut() { Some(task) => task.await, None => std::future::pending().await } } => {
                    updating = None;
                    Arc::new(result.map_err(|error| Failure::new(error.to_string()))?)
                }
            };
            flow.deliver(
                link,
                output,
                Packet {
                    watch,
                    subscription: id,
                    number: next.fetch_add(1, Ordering::Relaxed),
                    event: Event::Piece {
                        watched: Box::new(fastctx_types::session::Watched::Documents {
                            frame: Box::new(Arc::unwrap_or_clone(frame)),
                        }),
                    },
                },
                consumed,
            )
            .await?;
        }
    }
    let held = request.held.take();
    let (lease, opened) = if request.goal {
        let account = fastctx_types::access::HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
        (None, crate::goals::watch::opening(node, &request.resident, &account).await?)
    } else {
        opening(node, &request.resident, request.composer.clone(), held.as_ref(), request.live_only).await?
    };
    drop(held);
    drop(memory);
    drop(permit);
    let _lease = lease;
    let Opening { pieces, mut events, slim } = opened;
    let mut told = Told::new(node, &request.resident, request.now && request.composer.is_none());
    for piece in pieces.into_iter().chain(told.first().map(super::OpeningPiece::Made)) {
        let watched = piece.made().await?;
        flow.deliver(
            link,
            output,
            Packet {
                watch,
                subscription: id,
                number: next.fetch_add(1, Ordering::Relaxed),
                event: Event::Piece { watched: Box::new(watched) },
            },
            consumed,
        )
        .await?;
    }
    loop {
        let watched = tokio::select! {
            event = events.recv() => match event {
                Ok(Some(event)) => {
                    if request.goal && !crate::goals::watch::is_goal(&event) { continue; }
                    if !crate::goals::visible(node, crate::admission::seen::Looker::Asker(&asker), &request.resident, &event) { continue; }
                    { let marked = Arc::unwrap_or_clone(event); super::likeness::watched(marked.event, marked.mark, slim.as_ref(), request.live_only) }
                }
                Ok(None) => return Ok(()),
                Err(error) => return Err(Failure::new(error.to_string())),
            },
            now = told.changed(node) => now,
        };
        if let Some(watched) = watched {
            flow.deliver(
                link,
                output,
                Packet {
                    watch,
                    subscription: id,
                    number: next.fetch_add(1, Ordering::Relaxed),
                    event: Event::Piece { watched: Box::new(watched) },
                },
                consumed,
            )
            .await?;
        }
    }
}

#[derive(Default)]
struct Flow(fastctx_net::watch_flow::Flow);
impl Flow {
    async fn deliver(
        &mut self,
        link: &Arc<Link>,
        output: &mpsc::Sender<Output>,
        packet: Packet,
        consumed: &mut tokio::sync::watch::Receiver<Option<u64>>,
    ) -> Result<(), Failure> {
        let number = packet.number;
        let prepared = watch_mux::prepare(packet).await.map_err(Failure::new)?;
        let bytes = prepared.bytes();
        self.0.ready(bytes, consumed).await?;
        let encoded = prepared.encode(link.clone()).await.map_err(Failure::new)?;
        send_encoded(output, encoded).await?;
        self.0.sent(number, bytes);
        Ok(())
    }
}

async fn send(link: &Arc<Link>, output: &mpsc::Sender<Output>, packet: Packet) -> Result<(), Failure> {
    let encoded = watch_mux::encode(link.clone(), packet).await.map_err(Failure::new)?;
    send_encoded(output, encoded).await
}

async fn send_encoded(output: &mpsc::Sender<Output>, encoded: watch_mux::Encoded) -> Result<(), Failure> {
    let (sent, written) = oneshot::channel();
    tokio::time::timeout(Duration::from_secs(30), output.send(Output::Packet { encoded, sent }))
        .await
        .map_err(|_| Failure::new("the shared watch writer queue stayed full for 30 s"))?
        .map_err(|_| Failure::new("the shared watch writer closed"))?;
    written.await.map_err(|_| Failure::new("the shared watch packet was cancelled before it was written"))
}
async fn cancel(output: &mpsc::Sender<Output>, subscription: u64) -> Result<(), Failure> {
    let (cancelled, received) = oneshot::channel();
    tokio::time::timeout(Duration::from_secs(30), async {
        output.send(Output::Cancel { subscription, cancelled }).await.map_err(|_| ())?;
        received.await.map_err(|_| ())
    })
    .await
    .map_err(|_| Failure::new("cancelling the watch packet did not finish within 30 s"))?
    .map_err(|_| Failure::new("the shared watch writer closed"))
}
