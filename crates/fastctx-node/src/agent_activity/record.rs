//! Project a native agent into a viewer's page or a collaboration tree.
//! Codex uses a working store to join item and timing pages. Neither host
//! needs to spool the resulting stream of conversation events.

use crate::timeline::spill::Spill;
use fastctx_hosts::codex::follow::{Keeping, Timing};
use fastctx_types::session::{HostAgentStart, SessionEvent};
use jiff::Timestamp;
use serde_json::Value;

pub(crate) trait Projection: Send + 'static {
    fn reset(&mut self);
    fn receive(&mut self, offset: u32, event: SessionEvent) -> Result<(), String>;
}

pub(crate) struct Record<P> {
    pub agent: Option<HostAgentStart>,
    pub unavailable: Option<String>,
    pub first: Option<Timestamp>,
    pub count: u32,
    pub output: P,
    work: Spill,
}

impl<P: Projection> Record<P> {
    pub(super) fn new(work: Spill, output: P) -> Self {
        Self { agent: None, unavailable: None, first: None, count: 0, output, work }
    }

    pub(super) fn restart(&mut self) {
        self.first = None;
        self.count = 0;
        self.output.reset();
    }

    pub(super) fn append(&mut self, event: SessionEvent) -> Result<(), String> {
        self.first.get_or_insert(event.at);
        self.output.receive(self.count, event)?;
        self.count = self.count.checked_add(1).ok_or("the agent's record has too many events")?;
        Ok(())
    }
}

impl<P: Projection> Keeping for Record<P> {
    fn begin(&mut self) -> Result<(), String> {
        self.restart();
        self.work.begin()
    }
    fn time(&mut self, turn: &str, id: &str, timing: Timing) -> Result<(), String> {
        self.work.time(turn, id, timing)
    }
    fn timing(&mut self, turn: &str, id: &str) -> Result<Option<Timing>, String> {
        self.work.timing(turn, id)
    }
    fn item(&mut self, turn: &str, entry: Value) -> Result<(), String> {
        self.work.item(turn, &entry)
    }
    fn items_of(&mut self, turn: &str, from: usize, limit: usize) -> Result<Vec<Value>, String> {
        self.work.items_of(turn, from, limit)
    }
    fn entry(&mut self, entry: Value) -> Result<(), String> {
        self.work.entry(&entry)
    }
    fn entries(&mut self, from: usize, limit: usize) -> Result<Vec<Value>, String> {
        self.work.entries(from, limit)
    }
    fn event(&mut self, event: SessionEvent) -> Result<(), String> {
        self.append(event)
    }
}
