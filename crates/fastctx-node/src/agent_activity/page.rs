//! Select a page as the host projects its events in chronological order.
//! Backward reads retain a rolling tail. Forward reads fill once. Both
//! validate the boundary against the new projection before answering.

use super::{Projection, Record};
use fastctx_types::session::{AgentActivity, AgentWindow, SessionEvent};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

const EVENTS: usize = 256;
const PAGE_BYTES: usize = 4 * 1024 * 1024;
const ANSWER_BYTES: usize = fastctx_net::data::MAX_BODY - 1024 * 1024;
const CHANGED: &str = "the agent's history changed; reopen it";

struct Row {
    offset: u32,
    bytes: usize,
    event: SessionEvent,
}

impl Row {
    fn anchor(&self) -> Result<[u8; 32], String> {
        fingerprint(&self.event)
    }
}

fn fingerprint(event: &SessionEvent) -> Result<[u8; 32], String> {
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, event).map_err(|e| e.to_string())?;
    Ok(hash.finalize().into())
}

pub(super) struct Selection {
    window: Option<AgentWindow>,
    rows: VecDeque<Row>,
    bytes: usize,
    full: bool,
}

impl Selection {
    pub(super) fn new(window: Option<AgentWindow>) -> Self {
        Self { window, rows: VecDeque::new(), bytes: 0, full: false }
    }
}

impl Projection for Selection {
    fn reset(&mut self) {
        self.rows.clear();
        self.bytes = 0;
        self.full = false;
    }

    fn receive(&mut self, offset: u32, event: SessionEvent) -> Result<(), String> {
        let forward = match self.window {
            Some(AgentWindow::Earlier { offset: at, anchor } | AgentWindow::Later { offset: at, anchor })
                if at == offset =>
            {
                return if fingerprint(&event)? == anchor { Ok(()) } else { Err(CHANGED.into()) };
            }
            Some(AgentWindow::Earlier { offset: at, .. }) if offset > at => return Ok(()),
            Some(AgentWindow::Later { offset: at, .. }) => {
                if offset < at || self.full || self.rows.len() >= EVENTS {
                    return Ok(());
                }
                true
            }
            _ => false,
        };
        let bytes = fastctx_types::json_size(&event).map_err(|e| e.to_string())? + 1;
        if self.window.is_none() {
            // Older clients request one response and cannot fetch a second page.
            if self.bytes.saturating_add(bytes) > ANSWER_BYTES {
                return Err("this agent's record needs a viewer that can read it in pages".into());
            }
        } else if forward {
            if !self.rows.is_empty() && self.bytes.saturating_add(bytes) > PAGE_BYTES {
                self.full = true;
                return Ok(());
            }
        } else {
            while self.rows.len() >= EVENTS || self.bytes.saturating_add(bytes) > PAGE_BYTES {
                let Some(row) = self.rows.pop_front() else { break };
                self.bytes -= row.bytes;
            }
        }
        self.rows.push_back(Row { offset, bytes, event });
        self.bytes = self.bytes.saturating_add(bytes);
        Ok(())
    }
}

impl Record<Selection> {
    pub(super) fn finish(self) -> Result<AgentActivity, String> {
        let Selection { window, rows, bytes, .. } = self.output;
        if let Some(AgentWindow::Earlier { offset, .. } | AgentWindow::Later { offset, .. }) = window
            && offset >= self.count
        {
            return Err(CHANGED.into());
        }
        if bytes > ANSWER_BYTES {
            return Err("one agent event is too large to send".into());
        }
        let mut answer = AgentActivity { agent: self.agent, unavailable: self.unavailable, ..Default::default() };
        if let Some(first) = rows.front()
            && first.offset > 0
        {
            answer.earlier = Some(AgentWindow::Earlier { offset: first.offset, anchor: first.anchor()? });
        }
        if let Some(last) = rows.back()
            && last.offset + 1 < self.count
        {
            answer.later = Some(AgentWindow::Later { offset: last.offset, anchor: last.anchor()? });
        }
        answer.events = rows.into_iter().map(|row| row.event).collect();
        Ok(answer)
    }
}
