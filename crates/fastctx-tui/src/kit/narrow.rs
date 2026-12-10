//! What narrows a list: typed after `/`, shown over the list while it
//! stands, and let go with Esc. The page asks what is typed and keeps of
//! its items those that answer it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::paint::{self, Row};
use crate::text;

#[derive(Default)]
pub struct Narrow {
    typed: Option<Editor>,
    /// Whether the keys go to what is typed.
    typing: bool,
}

impl Narrow {
    /// What is typed; nothing while the list is not narrowed.
    pub fn query(&self) -> &str {
        self.typed.as_ref().map(Editor::text).unwrap_or_default()
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn is_on(&self) -> bool {
        self.typed.is_some()
    }

    pub fn paste(&mut self, pasted: &str) -> bool {
        match (&mut self.typed, self.typing) {
            (Some(typed), true) => {
                typed.insert(&text::first_line(pasted));
                true
            }
            _ => false,
        }
    }

    /// A key: true where it was for the narrowing, and the list is to
    /// begin at its first item again.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        if self.typing {
            match key.code {
                KeyCode::Esc => {
                    self.typed = None;
                    self.typing = false;
                }
                KeyCode::Enter | KeyCode::Down | KeyCode::Up => self.typing = false,
                _ => {
                    if let Some(typed) = &mut self.typed {
                        let _ = matches!(typed.key(key), Edit::Unhandled);
                    }
                }
            }
            return true;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return false;
        }
        match key.code {
            KeyCode::Char('/') => {
                self.typed.get_or_insert_with(Editor::single);
                self.typing = true;
                true
            }
            KeyCode::Esc if self.typed.is_some() => {
                self.typed = None;
                true
            }
            _ => false,
        }
    }

    /// The line it is typed on, over the list, and a blank one under it.
    pub fn rows(&self, ctx: &Ctx) -> Vec<Row> {
        let look = &ctx.look;
        let Some(typed) = &self.typed else { return Vec::new() };
        let mark = Span::styled("/ ", look.text(if self.typing { Role::Accent } else { Role::Faint }));
        vec![
            Row::new(Line::from(vec![mark, Span::styled(typed.text().to_string(), look.text(Role::Text))])),
            Row::blank(),
        ]
    }

    /// Puts the terminal's caret after what is typed, on the list's first
    /// line of a page laid out as `paint::frame` lays it.
    pub fn caret(&self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        if let (true, Some(typed)) = (self.typing, &self.typed) {
            let parts = paint::frame(area);
            let width = (parts.body.width as usize).saturating_sub(2);
            let (_, caret) = typed.layout(width, ctx.look.text(Role::Text));
            frame.set_cursor_position(Position::new(parts.body.x + 2 + caret.1 as u16, parts.body.y));
        }
    }
}
