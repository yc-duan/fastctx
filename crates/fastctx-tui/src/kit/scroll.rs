//! Rows that are read rather than chosen from: where the view starts, moved
//! by the arrows and the page keys, with a mark at the side where more lies
//! above or below.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;

use crate::app::Ctx;
use crate::design::Role;
use crate::paint::{self, Row};
use crate::text;

#[derive(Default)]
pub struct Scroll {
    top: usize,
    /// The rows there were and the height they were shown in, as last drawn.
    total: usize,
    height: usize,
}

impl Scroll {
    /// Moves the view for a key; whether the key was one that moves it.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let page = self.height.saturating_sub(2).max(1);
        let last = self.total.saturating_sub(self.height);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.top = self.top.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.top = (self.top + 1).min(last),
            KeyCode::PageUp => self.top = self.top.saturating_sub(page),
            KeyCode::PageDown | KeyCode::Char(' ') => self.top = (self.top + page).min(last),
            KeyCode::Home => self.top = 0,
            KeyCode::End => self.top = last,
            _ => return false,
        }
        true
    }

    /// Shows the last of `total` rows in a view `height` high.
    pub fn to_end(&mut self, total: usize, height: usize) {
        self.top = total.saturating_sub(height);
    }

    /// Back to the first row: what is shown is something else now.
    pub fn reset(&mut self) {
        self.top = 0;
    }

    pub fn draw(&mut self, ctx: &Ctx, buffer: &mut Buffer, area: Rect, rows: &[Row]) {
        // The titles of its sections hang in the margin, where it has one.
        let margin = paint::margin_beside(area);
        let rows = &paint::hung(rows, margin.map_or(0, |margin| margin.width as usize), &ctx.look);
        self.total = rows.len();
        self.height = area.height as usize;
        self.top = self.top.min(self.total.saturating_sub(self.height));
        paint::rows(buffer, area, rows, self.top, None, &ctx.look);
        if let Some(margin) = margin {
            paint::heads(buffer, margin, rows, self.top, &ctx.look);
        }
        let mark = |buffer: &mut Buffer, y: u16, mark: &'static str| {
            text::Layout::default().write_line(
                buffer,
                Rect::new(area.right().saturating_sub(1), y, 1, 1),
                &Line::styled(mark, ctx.look.text(Role::Faint)),
            );
        };
        if self.top > 0 {
            mark(buffer, area.y, "↑");
        }
        if self.top + self.height < self.total {
            mark(buffer, area.bottom().saturating_sub(1), "↓");
        }
    }
}
