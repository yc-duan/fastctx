//! One worker controls a desktop at a time. The permission is device
//! state; the worker and its handles last only for the current task.
use super::{device::Device, leases::Pair, session, watch::Watch};
use crate::Node;
use fastctx_net::{directory::View, link::Link};
use fastctx_platform::{sync::Mutex, task};
use fastctx_types::{
    MachineName, ResidentId,
    access::{HubAccount, HubId},
    desktop::{Answer, Issue, Operation},
};
use std::{sync::Arc, time::Duration};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Holder {
    pub scope: HubAccount,
    pub origin: MachineName,
    pub resident: ResidentId,
    pub pair: Pair,
}

pub(super) type Message = (Operation, oneshot::Sender<Answer>, OwnedSemaphorePermit);
type Work = mpsc::Sender<Message>;

struct Seat {
    holder: Holder,
    key: String,
    idle: Arc<Semaphore>,
    work: Work,
    stop: Option<oneshot::Sender<()>>,
    done: Closing,
}

pub(super) type Closing = watch::Receiver<bool>;

impl Seat {
    fn stop(&mut self) -> Closing {
        self.stop.take();
        self.done.clone()
    }
}

#[derive(Default)]
pub(super) struct Station {
    seat: Mutex<Option<Seat>>,
    pub(super) device: Device,
}

async fn stopped(mut done: Closing) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(3), done.wait_for(|exited| *exited)).await, Ok(Ok(_)))
}

impl Station {
    pub(super) fn directory(&self, hub: &HubId, view: &View) {
        let mut slot = self.seat.lock();
        if let Some(seat) = slot.as_mut() {
            let h = &seat.holder;
            if &h.scope.hub == hub && Pair::live(view, &h.scope, &h.origin).as_ref() != Some(&h.pair) {
                seat.stop.take();
            }
        }
    }

    pub(super) fn stop_account(&self, scope: &HubAccount) -> Option<Closing> {
        self.seat.lock().as_mut().filter(|s| &s.holder.scope == scope).map(Seat::stop)
    }

    pub(super) fn stopping(&self, scope: &HubAccount) -> bool {
        self.seat.lock().as_ref().is_some_and(|s| &s.holder.scope == scope && (s.stop.is_none() || s.work.is_closed()))
    }

    fn departed(&self, key: &str) -> Option<Holder> {
        let mut slot = self.seat.lock();
        if slot.as_ref().is_none_or(|s| s.key != key) {
            return None;
        }
        slot.take().map(|s| s.holder)
    }

    fn launch(node: &Arc<Node>, link: &Link, holder: Holder, key: String) -> Seat {
        let (work, queue) = mpsc::channel(1);
        let (stop, cancel) = oneshot::channel();
        let (ended, done) = watch::channel(false);
        let (root, status) = (node.root.clone(), link.subscribe());
        let origin = Watch { owner: Arc::downgrade(node), holder: holder.clone(), key: key.clone() };
        task::spawn(async move {
            let emergency = session::serve(root, queue, cancel, status, &origin).await;
            let Some(node) = origin.owner.upgrade() else { return };
            if emergency {
                let (answer, _) = Device::update(&node, &origin.holder.scope, false).await;
                if !matches!(answer, Answer::Updated { .. }) {
                    node.log
                        .line(format_args!("Computer Use was stopped locally but the preference could not be saved"));
                }
            }
            let old = node.desktop.station.departed(&origin.key);
            ended.send_replace(true);
            if let Some(holder) = old {
                super::routing::ended(&node, holder, origin.key).await;
            }
        });
        Seat { holder, key, idle: Arc::new(Semaphore::new(1)), work, stop: Some(stop), done }
    }

    fn request(
        &self,
        node: &Arc<Node>,
        link: &Link,
        holder: Holder,
        op: &Operation,
        version: u64,
    ) -> Result<(Work, OwnedSemaphorePermit), Issue> {
        if node.desk.occupied() {
            return Err(Issue::Busy);
        }
        let mut slot = self.seat.lock();
        if version != self.device.version() {
            return Err(Issue::Cancelled);
        }
        if !link.view_current()
            || Pair::live(&link.view(), &holder.scope, &holder.origin).as_ref() != Some(&holder.pair)
        {
            return Err(Issue::Expired);
        }
        if let Operation::Open { grant, action } = op {
            if grant.len() != 32 || !action.starts_session() {
                return Err(Issue::InvalidInput);
            }
            if slot.is_some() {
                return Err(Issue::Busy);
            }
            *slot = Some(Self::launch(node, link, holder.clone(), grant.clone()));
        }
        let seat = slot.as_ref().filter(|s| s.holder == holder && s.stop.is_some()).ok_or(Issue::Expired)?;
        match op {
            Operation::Open { grant, .. } | Operation::Use { grant, .. } if *grant == seat.key => {}
            _ => return Err(Issue::Expired),
        }
        let idle = seat.idle.clone().try_acquire_owned().map_err(|_| Issue::Busy)?;
        Ok((seat.work.clone(), idle))
    }

    pub(super) async fn run(&self, node: &Arc<Node>, link: &Link, holder: Holder, op: Operation) -> Answer {
        if let Operation::Access { enabled } = op {
            let (answer, closing) = Device::update(node, &holder.scope, enabled).await;
            if let Some(done) = closing
                && !stopped(done).await
            {
                return Issue::Uncertain.answer();
            }
            return answer;
        }
        if let Operation::Release { grant } = &op {
            let closing = self.seat.lock().as_mut().filter(|s| s.holder == holder && s.key == *grant).map(Seat::stop);
            if let Some(done) = closing
                && !stopped(done).await
            {
                return Issue::Uncertain.answer();
            }
            return Answer::Closed;
        }
        let version = self.device.version();
        if let Err(issue) = Device::enabled(node, &holder.scope).await {
            return issue.answer();
        }
        if op == Operation::Setup {
            let result = node.desktop.setup.check(&node.root).await;
            return if version == self.device.version() { result } else { Issue::Cancelled.answer() };
        }
        // A new turn may arrive before the preceding release. Wait for
        // that one worker, never replace it while an input is in flight.
        if let Operation::Open { grant, .. } = &op {
            let closing = self
                .seat
                .lock()
                .as_mut()
                .filter(|s| {
                    s.holder == holder && s.key != *grant && (s.stop.is_none() || s.idle.available_permits() != 0)
                })
                .map(Seat::stop);
            if let Some(done) = closing
                && !stopped(done).await
            {
                return Issue::Busy.answer();
            }
        }
        let (work, idle) = match self.request(node, link, holder, &op, version) {
            Ok(found) => found,
            Err(issue) => return issue.answer(),
        };
        let (send, reply) = oneshot::channel();
        let changing = matches!(&op,Operation::Use{action,..} if !action.starts_session());
        if work.try_send((op, send, idle)).is_err() {
            return Issue::Expired.answer();
        }
        match tokio::time::timeout(Duration::from_secs(37), reply).await {
            Ok(Ok(result)) => result,
            _ if changing => Issue::Uncertain.answer(),
            _ => Issue::Unavailable.answer(),
        }
    }
}

pub(super) fn finished(answer: &Answer) -> bool {
    matches!(answer,Answer::Unavailable{reason} if !reason.recoverable())
}
