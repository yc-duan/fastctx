//! One local observation connection per World, negotiated with the node. Dropping
//! a viewer unsubscribes that viewer; the last one closes the shared connection.

mod connection;

use crate::{CallError, Error, World};
use fastctx_net::{
    watch_ipc::{self, PendingCommand},
    watch_queue,
};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    Call,
    ipc::{ClientFrame, Failure},
    session::Watched,
    watching::local::{Command, Subscription},
};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use tokio::sync::{Notify, mpsc};

type Piece = Result<(u64, Watched), Failure>;

#[derive(Default)]
pub(crate) struct Pool {
    shared: tokio::sync::Mutex<Weak<Shared>>,
}
impl Pool {
    pub async fn watch(&self, world: &World, request: Subscription) -> Result<crate::Watching, Error> {
        tokio::time::timeout(watch_ipc::TIMEOUT, self.open(world, request))
            .await
            .map_err(|_| Error::Other("opening the local shared watch did not finish within 30 s".into()))?
    }

    async fn open(&self, world: &World, request: Subscription) -> Result<crate::Watching, Error> {
        let mut slot = self.shared.lock().await;
        if let Some(shared) = slot.upgrade()
            && !shared.closed()
        {
            // One holding as many viewers as it may leaves the next one a
            // connection of its own, as a node without shared watches does.
            if request.documents.is_some() && !shared.composer_documents {
                return Err(older_documents().into());
            }
            if !shared.full() {
                return shared.subscribe(request).map(watching).map_err(Error::Call);
            }
            if request.documents.is_some() {
                return Err(CallError::Failed(Failure::not_run("the local document watch pool is full")).into());
            }
            drop(slot);
            let client = world.connect().await?;
            return Ok(client.watch(request.call()).await?);
        }
        let mut client = world.connect().await?;
        if request.documents.is_some() && (!client.composer_documents || !client.watch_many) {
            return Err(older_documents().into());
        }
        if !client.watch_many {
            return Ok(client.watch(request.call()).await?);
        }
        if request.goal.is_some() && !client.goal_runtime {
            return Err(Error::Call(older_goal()));
        }
        if request.collaboration && !client.collaboration_watch {
            return Err(Error::Call(older_collaboration()));
        }
        client.next += 1;
        client
            .connection
            .send(&crate::to_json(&ClientFrame::Call { id: client.next, call: Call::WatchMany, submission: None }))
            .await
            .map_err(CallError::Broken)?;
        let (commands, incoming) = mpsc::channel(2 * watch_ipc::SUBSCRIPTIONS + 1);
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            commands,
            wake: Notify::new(),
            composer_documents: client.composer_documents,
            goal_runtime: client.goal_runtime,
            collaboration_watch: client.collaboration_watch,
            watch_live: client.watch_live && client.timeline_reads,
        });
        let watching = shared.subscribe(request)?;
        *slot = Arc::downgrade(&shared);
        tokio::spawn(async move {
            let serving = connection::run(shared.clone(), client.connection, incoming);
            if fastctx_platform::task::guarded(serving).await.is_err() {
                // Each viewer owns the pool too. Release senders even if
                // the connection task missed its usual shutdown.
                Shared::fail(&mut shared.state.lock(), Failure::new("the local watch connection stopped unexpectedly"));
            }
        });
        Ok(self::watching(watching))
    }
}

fn watching(watching: Watching) -> crate::Watching {
    crate::Watching { transport: crate::WatchingTransport::LocalMany(watching) }
}
pub(crate) fn older_documents() -> CallError {
    CallError::Failed(Failure::unsupported("this node does not support native composer documents"))
}
fn older_goal() -> CallError {
    CallError::Failed(Failure::not_run(fastctx_types::goals::words::OLDER_NODE))
}
pub(crate) fn older_timeline() -> CallError {
    CallError::Failed(Failure::unsupported("this node does not support live-only watches; update it"))
}
pub(crate) fn older_collaboration() -> CallError {
    CallError::Failed(Failure::not_run(fastctx_types::collab_prompt::WATCH_NODE_OLD))
}

struct Slot {
    sender: watch_queue::Sender<Piece>,
    expected: u64,
}
#[derive(Default)]
struct State {
    next: u64,
    slots: HashMap<u64, Slot>,
    acknowledged: HashMap<u64, u64>,
    closed: bool,
}
struct Shared {
    state: Mutex<State>,
    commands: mpsc::Sender<PendingCommand>,
    wake: Notify,
    composer_documents: bool,
    goal_runtime: bool,
    collaboration_watch: bool,
    watch_live: bool,
}
impl Shared {
    fn closed(&self) -> bool {
        self.state.lock().closed
    }

    fn full(&self) -> bool {
        self.state.lock().slots.len() >= watch_ipc::SUBSCRIPTIONS
    }

    fn subscribe(self: &Arc<Self>, request: Subscription) -> Result<Watching, CallError> {
        if request.goal.is_some() && !self.goal_runtime {
            return Err(older_goal());
        }
        if request.live_only && !self.watch_live {
            return Err(older_timeline());
        }
        if request.collaboration && !self.collaboration_watch {
            return Err(older_collaboration());
        }
        let mut state = self.state.lock();
        if state.closed {
            return Err(CallError::Failed(Failure::new("the local shared watch closed")));
        }
        if state.slots.len() >= watch_ipc::SUBSCRIPTIONS {
            return Err(CallError::Failed(Failure::not_run(
                "the local shared watch has reached its subscription limit",
            )));
        }
        state.next = state
            .next
            .checked_add(1)
            .ok_or_else(|| CallError::Failed(Failure::new("the local watch exhausted its subscription numbers")))?;
        let id = state.next;
        let command = PendingCommand::new(&Command::Subscribe { id, subscription: Box::new(request) })
            .map_err(CallError::Broken)?;
        self.commands
            .try_send(command)
            .map_err(|_| CallError::Failed(Failure::not_run("the local watch command queue is full")))?;
        let (sender, receiver) = watch_queue::channel(|piece: &Piece| match piece {
            Ok((_, piece)) => watch_queue::watched_size(piece),
            Err(error) => (error.message.len(), None),
        });
        state.slots.insert(id, Slot { sender, expected: 0 });
        Ok(Watching { shared: self.clone(), id, receiver })
    }

    fn remove(&self, id: u64) {
        let mut state = self.state.lock();
        if state.slots.remove(&id).is_some() {
            state.acknowledged.remove(&id);
            if state.slots.is_empty() {
                state.closed = true;
            } else if PendingCommand::new(&Command::Unsubscribe { id })
                .ok()
                .is_none_or(|command| self.commands.try_send(command).is_err())
            {
                Self::fail(&mut state, Failure::new("the local watch could not send its unsubscribe"));
            }
        }
        self.wake.notify_one();
    }

    fn consumed(&self, id: u64, number: u64) {
        let mut state = self.state.lock();
        if state.slots.contains_key(&id) {
            state.acknowledged.entry(id).and_modify(|through| *through = (*through).max(number)).or_insert(number);
            self.wake.notify_one();
        }
    }

    fn fail(state: &mut State, failure: Failure) {
        state.closed = true;
        state.acknowledged.clear();
        for (_, slot) in state.slots.drain() {
            let _ = slot.sender.send(Err(failure.clone()));
        }
    }
}

pub(crate) struct Watching {
    shared: Arc<Shared>,
    id: u64,
    receiver: watch_queue::Receiver<Piece>,
}
#[derive(Clone)]
pub(crate) struct Input {
    shared: Arc<Shared>,
    id: u64,
}
impl Input {
    pub fn send(&self, input: fastctx_types::composer::sync::Input) -> Result<(), CallError> {
        if !self.shared.state.lock().slots.contains_key(&self.id) {
            return Err(CallError::Failed(Failure::not_run("the document subscription is closed")));
        }
        let command = PendingCommand::new(&Command::Composer { id: self.id, input: Box::new(input) })
            .map_err(CallError::Broken)?;
        self.shared
            .commands
            .try_send(command)
            .map_err(|_| CallError::Failed(Failure::not_run("the document input queue is full")))
    }
}
impl Watching {
    pub(crate) fn input(&self) -> Input {
        Input { shared: self.shared.clone(), id: self.id }
    }
    pub async fn next(&mut self) -> Result<Option<Watched>, CallError> {
        match self.receiver.recv().await {
            Ok(Some(Ok((number, piece)))) => {
                self.shared.consumed(self.id, number);
                Ok(Some(piece))
            }
            Ok(Some(Err(failure))) => {
                self.shared.remove(self.id);
                Err(CallError::Failed(failure))
            }
            Ok(None) => Ok(None),
            Err(error) => {
                self.shared.remove(self.id);
                Err(CallError::Failed(Failure::new(error.to_string())))
            }
        }
    }
}
impl Drop for Watching {
    fn drop(&mut self) {
        self.shared.remove(self.id);
    }
}
