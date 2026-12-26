//! A remote workbench owns its host, login checks and usage ledger.
//! The caller can provide task material, but never host configuration.
use super::{
    super::{Answer, host::Local},
    archive::Lease,
    wire::{self, CLOSED, Event, INVALID, Problem, Request},
};
use crate::Node;
use fastctx_net::{
    data::{Stream, WriteHalf},
    link::{Caller, Link},
};
use fastctx_types::{access::HubAccount, background::Execution, ipc::Failure, memories::problems};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::timeout};

pub(crate) async fn serve(
    node: &Arc<Node>,
    link: &Arc<Link>,
    caller: &Caller,
    execution: Execution,
    stream: Stream,
) -> Result<(), Failure> {
    let (reader, writer) = stream.split();
    let (tx, requests) = mpsc::channel(1);
    let mut worker = Worker { node, link, caller, execution, writer, requests, next: 0 };
    tokio::select! {
        result=wire::read(reader,tx)=>result,
        result=worker.serve()=>result,
    }
    .map_err(|_| Failure::new(CLOSED))
}

struct Worker<'a> {
    node: &'a Arc<Node>,
    link: &'a Arc<Link>,
    caller: &'a Caller,
    execution: Execution,
    requests: mpsc::Receiver<Request>,
    writer: WriteHalf,
    next: u64,
}

const IDLE: Duration = Duration::from_secs(120);

impl Worker<'_> {
    fn current(&self) -> bool {
        let view = self.link.view();
        self.link.view_current()
            && view.task_handoff
            && self.node.link_of(self.link.hub()).is_some_and(|l| Arc::ptr_eq(&l, self.link))
            && view.account(&self.caller.account).is_some_and(|a| !a.locked && a.opened == self.execution.opened)
            && fastctx_net::memories::runner(&view, &self.caller.account, self.execution.runner.worker())
                .is_some_and(|m| m.key == self.caller.key && m.online)
            && fastctx_net::memories::routing::execution(&view, &self.caller.account, &self.execution.runner)
                .is_some_and(|m| m.name == view.me)
    }

    async fn tell(&mut self, event: Event) -> Result<(), String> {
        if !self.current() {
            return Err(CLOSED.into());
        }
        wire::send(&mut self.writer, event).await
    }

    async fn serve(&mut self) -> Result<(), String> {
        if !self.current() {
            return Err(CLOSED.into());
        }
        // Use a separate, non-waiting admission limit for hosted threads:
        // two workers selecting each other cannot hold one another's slots.
        let result = match self.node.background.hosts.try_acquire() {
            Ok(_slot) => self.host().await,
            Err(_) => Err(problems::BUSY.into()),
        };
        if let Err(why) = result {
            self.tell(Event::Failed(Problem::of(&why))).await?;
            // The control reply ends the data feed; let the caller receive
            // its classified error before either connection can be released.
            let _ = timeout(Duration::from_secs(5), self.requests.recv()).await;
        }
        Ok(())
    }

    async fn host(&mut self) -> Result<(), String> {
        let job = self.execution.job;
        let account = HubAccount { hub: self.link.hub().clone(), account: self.caller.account.clone() };
        let key = if job.archive().is_some() {
            let bytes = fastctx_net::sign::random::<32>().map_err(|_| CLOSED)?;
            Some(bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
        } else {
            None
        };
        let mut local = timeout(IDLE, Local::open(self.node, &account, &self.execution.runner, job, key.as_deref()))
            .await
            .map_err(|_| CLOSED)??;
        self.tell(Event::Ready { window: local.window() }).await?;
        loop {
            let request = timeout(IDLE, self.requests.recv()).await.map_err(|_| CLOSED)?.ok_or(CLOSED)?;
            if !self.current() || !local.permit.current(self.node) {
                return Err(CLOSED.into());
            }
            match request {
                Request::Start { input } => {
                    let answer = self.turn(&mut local, key.as_deref(), &input).await?;
                    let (ledger, account, runner) = (self.node.clone(), account.clone(), self.execution.runner.clone());
                    let answer = fastctx_platform::task::blocking(move || {
                        crate::usage::background(&ledger, &account, &runner, &answer, job.purpose())
                            .map_err(|_| problems::UNFINISHED.to_string())?;
                        Ok::<_, String>(answer)
                    })
                    .await?;
                    if !local.permit.current(self.node) {
                        return Err(CLOSED.into());
                    }
                    // A host failure may contain a local path or login detail.
                    let mut answer = answer;
                    answer.result = answer.result.map_err(|why| Problem::of(&why).message());
                    self.tell(Event::Finished(answer)).await?;
                }
                // A late cancellation or tool response never starts new work.
                Request::Stop | Request::Replied { .. } => {}
                Request::Steer { .. } => self.tell(Event::Steered(false)).await?,
                Request::Close => return Ok(()),
            }
        }
    }

    async fn turn(&mut self, local: &mut Local, key: Option<&str>, input: &str) -> Result<Answer, String> {
        let (calls, mut incoming) = mpsc::channel(4);
        let _lease = key.zip(local.job.archive()).map(|(key, dream)| Lease::bind(self.node, key, dream, calls));
        let mut pending = BTreeMap::new();
        let watching = self
            .node
            .usage
            .watching
            .get_or_insert_with(&crate::homes::key(&local.permit.runner.dir), || tokio::sync::watch::channel(()).0);
        let mut ledger = watching.subscribe();
        let mut turn = timeout(Duration::from_secs(85), local.start(input)).await.map_err(|_| CLOSED)??;
        self.tell(Event::Started).await?;
        let mut check = tokio::time::interval(Duration::from_secs(2));
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut recheck = tokio::time::interval(Duration::from_secs(30));
        recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            if !self.current() || !local.permit.current(self.node) {
                return turn.stop().await;
            }
            tokio::select! {
                answer=turn.finish()=>return answer,
                _=check.tick()=>{},
                _=async {
                    tokio::select!{_=ledger.changed()=>{},_=recheck.tick()=>{}}
                },if local.permit.assisted()=>{
                    if let Err(why)=local.permit.ongoing(local.model()).await{
                        let mut answer=turn.stop().await.map_err(|_|why.clone())?;
                        answer.result=Err(why);
                        return Ok(answer);
                    }
                }
                ()=local.compaction()=>if local.take_compaction(){self.tell(Event::Compacted).await?;},
                Some(call)=incoming.recv(),if pending.len()<4 && key.is_some()=>{
                    if call.reply.is_closed(){continue;}
                    self.next=self.next.checked_add(1).ok_or(INVALID)?;
                    pending.insert(self.next,call.reply);
                    self.tell(Event::Tool{id:self.next,name:call.name,input:call.input}).await?;
                }
                request=self.requests.recv()=>match request.ok_or(CLOSED)? {
                    Request::Steer{input}=>{
                        if !self.current() || !local.permit.current(self.node){return turn.stop().await}
                        let accepted=timeout(Duration::from_secs(15),turn.steer(&input)).await.is_ok_and(|r|r.is_ok());
                        self.tell(Event::Steered(accepted)).await?;
                    }
                    Request::Stop=>return turn.stop().await,
                    Request::Replied{id,reply}=>{
                        if let Some(sender)=pending.remove(&id){let _=sender.send(reply);}
                    }
                    _=>return Err(INVALID.into()),
                }
            }
        }
    }
}
