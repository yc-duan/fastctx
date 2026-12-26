//! The private worker owns turn order and the archive capability. Never put
//! that capability on the wire, even for a login on a shared computer.

use super::{
    super::Answer,
    destination,
    wire::{self, CLOSED, Event, INVALID, Request},
};
use crate::Node;
use fastctx_net::{
    data::{Stream, WriteHalf},
    link::{Feed, Link},
};
use fastctx_types::{
    access::{HubAccount, Purpose},
    background::{Execution, Job},
    memories::{Runner, archive_tools},
    remote::RemoteCall,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Notify, mpsc, oneshot},
    time::timeout,
};

type Reply<T> = oneshot::Sender<Result<T, String>>;

enum Command {
    Start { input: String, started: Reply<()>, answer: Reply<Answer> },
    Steer { input: String, accepted: Reply<()> },
    Stop,
}

#[derive(Default)]
struct Refresh {
    changed: AtomicBool,
    ready: Notify,
}

pub(in crate::background) struct Client {
    pub window: Option<u64>,
    commands: mpsc::Sender<Command>,
    refresh: Arc<Refresh>,
    call: tokio::task::JoinHandle<()>,
}

impl Drop for Client {
    fn drop(&mut self) {
        // Cancelling a streaming call also cancels its feed and the server's turn.
        self.call.abort();
    }
}

pub(in crate::background) struct Pending {
    commands: mpsc::Sender<Command>,
    answer: oneshot::Receiver<Result<Answer, String>>,
    complete: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.complete {
            let _ = self.commands.try_send(Command::Stop);
        }
    }
}

impl Pending {
    pub async fn finish(&mut self) -> Result<Answer, String> {
        let answer = (&mut self.answer).await;
        self.complete = true;
        answer.map_err(|_| CLOSED)?
    }
    pub async fn stop(&mut self) -> Result<Answer, String> {
        let _ = self.commands.try_send(Command::Stop);
        timeout(Duration::from_secs(10), self.finish()).await.map_err(|_| CLOSED)?
    }
    pub async fn steer(&self, input: &str) -> Result<(), String> {
        let (accepted, answer) = oneshot::channel();
        self.commands.try_send(Command::Steer { input: input.into(), accepted }).map_err(|_| CLOSED)?;
        timeout(Duration::from_secs(20), answer).await.map_err(|_| CLOSED)?.map_err(|_| CLOSED)?
    }
}

impl Client {
    pub async fn open(
        node: &Arc<Node>,
        account: &HubAccount,
        runner: &Runner,
        job: Job,
        grant: Option<&str>,
    ) -> Result<Self, String> {
        let link = node.link_of(&account.hub).ok_or(CLOSED)?;
        let machine = destination(&link, &account.account, runner).ok_or(CLOSED)?;
        let opened = link.view().account(&account.account).ok_or(CLOSED)?.opened;
        let execution = Execution { runner: runner.clone(), opened, job };
        let (commands, receive) = mpsc::channel(4);
        let (ready, window) = oneshot::channel();
        let refresh = Arc::<Refresh>::default();
        let worker = Worker {
            node: node.clone(),
            account: account.clone(),
            link: link.clone(),
            execution: execution.clone(),
            grant: grant.map(String::from),
            refresh: refresh.clone(),
            commands: receive,
            ready: Some(ready),
            started: None,
            answer: None,
            steer: None,
        };
        let feed: Feed = Box::new(move |stream| Box::pin(worker.pump(stream)));
        let request = RemoteCall::BackgroundTask { execution: Box::new(execution) };
        let user = account.account.clone();
        let call = fastctx_platform::task::spawn(async move {
            let _ = link.call_with_stream(&machine, &user, Purpose::Agents, request, feed).await;
        });
        let mut client = Self { window: None, commands, refresh, call };
        client.window = timeout(Duration::from_secs(120), window).await.map_err(|_| CLOSED)?.map_err(|_| CLOSED)??;
        Ok(client)
    }

    pub async fn start(&self, input: &str) -> Result<Pending, String> {
        let (started, ready) = oneshot::channel();
        let (answer, receive) = oneshot::channel();
        self.commands.try_send(Command::Start { input: input.into(), started, answer }).map_err(|_| CLOSED)?;
        let pending = Pending { commands: self.commands.clone(), answer: receive, complete: false };
        timeout(Duration::from_secs(90), ready).await.map_err(|_| CLOSED)?.map_err(|_| CLOSED)??;
        Ok(pending)
    }

    pub async fn compaction(&self) {
        self.refresh.ready.notified().await
    }
    pub fn take_compaction(&self) -> bool {
        self.refresh.changed.swap(false, Ordering::AcqRel)
    }
}

struct Worker {
    node: Arc<Node>,
    link: Arc<Link>,
    account: HubAccount,
    execution: Execution,
    grant: Option<String>,
    refresh: Arc<Refresh>,
    commands: mpsc::Receiver<Command>,
    ready: Option<Reply<Option<u64>>>,
    started: Option<Reply<()>>,
    answer: Option<Reply<Answer>>,
    steer: Option<Reply<()>>,
}

impl Worker {
    fn current(&self) -> bool {
        self.node.link_of(&self.account.hub).is_some_and(|l| Arc::ptr_eq(&l, &self.link))
            && self
                .link
                .view()
                .account(&self.account.account)
                .is_some_and(|a| !a.locked && a.opened == self.execution.opened)
            && destination(&self.link, &self.account.account, &self.execution.runner).is_some()
    }

    async fn pump(mut self, stream: Stream) -> Result<(), String> {
        let (reader, writer) = stream.split();
        let (tx, rx) = mpsc::channel(1);
        tokio::select! {
            r=wire::read(reader,tx)=>r,
            r=self.dispatch(rx,writer)=>r,
        }
    }

    fn command(&mut self, command: Command) -> Result<Option<Request>, String> {
        Ok(Some(match command {
            Command::Start { input, started, answer } if self.answer.is_none() && self.ready.is_none() => {
                self.started = Some(started);
                self.answer = Some(answer);
                Request::Start { input }
            }
            Command::Steer { input, accepted } if self.answer.is_some() && self.steer.is_none() => {
                self.steer = Some(accepted);
                Request::Steer { input }
            }
            Command::Stop if self.answer.is_some() => Request::Stop,
            Command::Steer { .. } | Command::Stop => return Ok(None),
            _ => return Err(INVALID.into()),
        }))
    }

    fn failed(&mut self, why: String) {
        if let Some(ready) = self.ready.take() {
            let _ = ready.send(Err(why));
        } else if let Some(started) = self.started.take() {
            let _ = started.send(Err(why));
        } else if let Some(answer) = self.answer.take() {
            let _ = answer.send(Err(why));
        }
    }

    async fn dispatch(&mut self, mut events: mpsc::Receiver<Event>, mut writer: WriteHalf) -> Result<(), String> {
        let mut tools = FuturesUnordered::new();
        let mut check = tokio::time::interval(Duration::from_secs(2));
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let incoming = tokio::select! {
                _=check.tick()=>None,
                event=events.recv()=>Some(event.ok_or(CLOSED)?),
                cmd=self.commands.recv()=>{
                    if !self.current(){return Err(CLOSED.into())}
                    if let Some(request)=self.command(cmd.ok_or(CLOSED)?)? {wire::send(&mut writer,request).await?;}
                    continue;
                },
                Some(reply)=tools.next(),if !tools.is_empty()=>{
                    if !self.current(){return Err(CLOSED.into())}
                    wire::send(&mut writer,reply).await?;
                    continue;
                },
            };
            if !self.current() {
                return Err(CLOSED.into());
            }
            match incoming {
                None => {}
                Some(Event::Ready { window }) => {
                    self.ready.take().ok_or(INVALID)?.send(Ok(window)).map_err(|_| CLOSED)?
                }
                Some(Event::Started) => self.started.take().ok_or(INVALID)?.send(Ok(())).map_err(|_| CLOSED)?,
                Some(Event::Steered(ok)) => {
                    if let Some(reply) = self.steer.take() {
                        let _ = reply.send(if ok { Ok(()) } else { Err(CLOSED.into()) });
                    }
                }
                Some(Event::Compacted) => {
                    self.refresh.changed.store(true, Ordering::Release);
                    self.refresh.ready.notify_one();
                }
                Some(Event::Tool { id, name, input }) => {
                    let dream = self.execution.job.archive().ok_or(INVALID)?;
                    if self.answer.is_none()
                        || self.started.is_some()
                        || tools.len() >= 4
                        || name == "run"
                        || !archive_tools(dream).contains(&name.as_str())
                    {
                        return Err(INVALID.into());
                    }
                    let grant = self.grant.clone().ok_or(INVALID)?;
                    let node = self.node.clone();
                    // The organizer can itself be waiting for a steer receipt.
                    // Keep reading both directions while the archive responds.
                    tools.push(async move {
                        let reply = crate::memories::tool(&node, grant, name, input).await.map_err(|e| e.message);
                        Request::Replied { id, reply }
                    });
                }
                Some(Event::Finished(answer)) if self.started.is_none() => {
                    tools.clear();
                    self.steer.take();
                    let _ = self.answer.take().ok_or(INVALID)?.send(Ok(answer));
                }
                Some(Event::Failed(reason)) => {
                    self.failed(reason.message());
                    return wire::send(&mut writer, Request::Close).await;
                }
                _ => return Err(INVALID.into()),
            }
        }
    }
}
