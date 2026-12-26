//! Short-lived context for successive saves of one plan. An idle thread
//! holds no work permit. The next revision always supplies its full text.
use super::{Background, Node, cards::Worker};
use fastctx_types::Address;
use std::{collections::VecDeque, time::Duration};
use tokio::{sync::OwnedSemaphorePermit, time::Instant};

const IDLE: Duration = Duration::from_secs(5 * 60);
const REVISIONS: u8 = 6;
const BUDGET: usize = 48 * 1024;
const MESSAGE_OVERHEAD: usize = 4096;

#[derive(Default)]
pub(super) struct Readers(VecDeque<(Reader, OwnedSemaphorePermit)>);

pub(super) struct Reader {
    owner: Address,
    device: String,
    version: u64,
    expires: Instant,
    thread: Background,
    budget: Budget,
}

#[derive(Default)]
pub(super) struct Budget {
    count: u8,
    bytes: usize,
}

impl Budget {
    fn fits(&self, window: usize, bytes: usize) -> bool {
        self.count < REVISIONS && self.bytes + bytes + MESSAGE_OVERHEAD <= BUDGET.min(window / 2)
    }
    pub fn finish(
        mut self,
        owner: &Address,
        device: &str,
        version: u64,
        mut session: super::Session<'_>,
        bytes: usize,
    ) -> Option<Reader> {
        if !session.thread.loaded() || !self.fits(session.window(), bytes) || session.thread.take_compaction() {
            return None;
        }
        self.count += 1;
        self.bytes += bytes + MESSAGE_OVERHEAD;
        if !self.fits(session.window(), 0) {
            return None;
        }
        Some(Reader {
            owner: owner.clone(),
            device: device.into(),
            version,
            expires: Instant::now() + IDLE,
            thread: session.thread,
            budget: self,
        })
    }
}

impl Reader {
    fn valid(&self, worker: &Worker<'_>) -> bool {
        self.expires > Instant::now()
            && self.thread.loaded()
            && worker.device(&self.owner).as_ref() == Some(&self.device)
    }

    pub fn resume(
        mut self,
        worker: &Worker<'_>,
        prior: Option<u64>,
        owner: &Address,
        bytes: usize,
    ) -> Option<(Background, Budget)> {
        if prior != Some(self.version)
            || self.owner != *owner
            || !self.valid(worker)
            || self.thread.take_compaction()
            || !self.budget.fits(self.thread.window.unwrap_or(128_000) as usize, bytes)
        {
            return None;
        }
        Some((self.thread, self.budget))
    }
}

impl Readers {
    pub fn take(&mut self, key: &str) -> Option<Reader> {
        let index = self.0.iter().position(|(held, _)| held.owner.resident.as_str() == key)?;
        self.0.remove(index).map(|(held, _)| held)
    }

    pub fn remember(&mut self, node: &Node, reader: Reader) {
        // If another network has all the spare slots, keep working cold.
        let slots = &node.background.idle_summaries;
        let permit = slots.clone().try_acquire_owned().ok().or_else(|| self.0.pop_front().map(|(_, slot)| slot));
        if let Some(permit) = permit {
            self.0.push_back((reader, permit));
        }
    }

    pub fn retire(&mut self, worker: &Worker<'_>) {
        if !self.0.is_empty()
            && !super::available(worker.node, &worker.assigned.account, &worker.assigned.settings.runner)
        {
            self.0.clear();
        } else {
            self.0.retain(|(reader, _)| reader.valid(worker));
        }
    }

    pub fn due(&self) -> Option<Instant> {
        self.0.front().map(|(reader, _)| reader.expires)
    }
}
