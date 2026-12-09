//! A text read on a page of its own, as a file is read: a plan handed over
//! for approval, what a tool gave back, anything too long for where it is
//! first shown.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use crate::app::{Act, Ctx};
use crate::kit::viewer::{Read, Viewer};
use crate::paint;
use crate::view::View;

pub struct ReadPage {
    /// The way to the page; the last is its own name.
    crumbs: Vec<String>,
    viewer: Viewer,
}

impl ReadPage {
    /// `name` says what kind of text it is, as a file's name does.
    pub fn new(crumbs: Vec<String>, name: &str, text: &str) -> Self {
        Self { crumbs, viewer: Viewer::new(name, text) }
    }
}

impl View for ReadPage {
    fn typing(&self) -> bool {
        self.viewer.typing()
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        self.viewer.paste(&text);
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if let Read::Took = self.viewer.key(ctx, &key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let parts = paint::frame(area);
        paint::header(frame.buffer_mut(), parts.header, &ctx.look, &self.crumbs, &Line::default());
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        self.viewer.draw(ctx, frame, body);
        let mut keys = self.viewer.keys(ctx);
        keys.push(("Esc", ctx.words.kit_back()));
        paint::footer(frame.buffer_mut(), parts.footer, &ctx.look, &keys);
    }
}
