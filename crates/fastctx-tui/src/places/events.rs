//! A read-only transcript of an agent the host ran alongside a conversation.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::MachineName;
use fastctx_types::session::SessionEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::app::Ctx;
use crate::kit::scroll::Scroll;
use crate::paint::Row;
use crate::transcript::Transcript;

pub struct Events {
    transcript: Transcript,
    scroll: Scroll,
    /// Nothing was read back yet: the view begins at the end.
    at_end: bool,
}

impl Events {
    pub fn new(here: Option<MachineName>) -> Self {
        Self { transcript: Transcript::new(here), scroll: Scroll::default(), at_end: true }
    }

    /// What it did, from its beginning: in place of what was held.
    pub fn set(&mut self, here: Option<MachineName>, events: Vec<SessionEvent>) {
        let details = self.transcript.details();
        self.transcript = Transcript::new(here);
        if details {
            self.transcript.toggle_details();
        }
        self.transcript.history(events);
    }

    /// Enter a new window at the edge adjoining the previous one.
    pub fn start_at(&mut self, at_end: bool) {
        self.at_end = at_end;
        self.scroll.reset();
    }

    pub fn is_empty(&self) -> bool {
        self.transcript.is_empty()
    }

    pub fn has_tools(&self) -> bool {
        self.transcript.has_tools()
    }

    pub fn details(&self) -> bool {
        self.transcript.details()
    }

    /// Whether the key was one of its own: it scrolls, or shows every
    /// tool's details.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        if key.code == KeyCode::Char('o') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.transcript.toggle_details();
            return true;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return false;
        }
        let moved = self.scroll.key(key);
        if moved {
            self.at_end = false;
        }
        moved
    }

    pub fn draw(&mut self, ctx: &Ctx, buffer: &mut Buffer, area: Rect) {
        let mut rows = Vec::new();
        for block in self.transcript.blocks(ctx, area.width as usize) {
            if block.lines.is_empty() {
                continue;
            }
            if block.blank && !rows.is_empty() {
                rows.push(Row::blank());
            }
            rows.extend(block.lines.iter().cloned().map(Row::new));
        }
        if self.at_end {
            self.scroll.to_end(rows.len(), area.height as usize);
        }
        self.scroll.draw(ctx, buffer, area, &rows);
    }
}
