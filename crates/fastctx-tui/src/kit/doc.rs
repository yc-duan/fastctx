//! A text written a page at a time: a note, a plan, a prompt, a file of a
//! skill. Enter begins a new line, as in any editor; the view follows the
//! caret. The page that holds it saves it, leaves it, or hands it to the
//! user's own editor (`outside`) and takes back what that wrote.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::Line;

use crate::app::Ctx;
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::text;

pub struct Doc {
    editor: Editor,
    /// The text as it was opened, or last saved.
    kept: String,
    /// The first row in view.
    top: usize,
    height: usize,
}

impl Doc {
    pub fn new(text: &str) -> Self {
        let mut editor = Editor::multi().with(text);
        editor.to_start();
        Self { editor, kept: text.to_string(), top: 0, height: 1 }
    }

    pub fn text(&self) -> &str {
        self.editor.text()
    }

    /// Whether it differs from what was opened or last saved.
    pub fn changed(&self) -> bool {
        self.editor.text() != self.kept
    }

    /// It was saved as it stands.
    pub fn saved(&mut self) {
        self.kept = self.editor.text().to_string();
    }

    /// The text written elsewhere takes its place: by the user's own
    /// editor, or by another version loaded over it.
    pub fn set(&mut self, text: &str) {
        self.editor.set(text);
        self.editor.to_start();
        self.top = 0;
    }

    pub fn paste(&mut self, text: &str) {
        self.editor.insert(text);
    }

    /// Whether the key was one that writes or moves in the text.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Enter if plain => {
                self.editor.insert("\n");
                true
            }
            KeyCode::PageUp | KeyCode::PageDown => {
                let step = KeyEvent::new(
                    if key.code == KeyCode::PageUp { KeyCode::Up } else { KeyCode::Down },
                    KeyModifiers::NONE,
                );
                for _ in 0..self.height.saturating_sub(1).max(1) {
                    self.editor.key(&step);
                }
                true
            }
            _ => !matches!(self.editor.key(key), Edit::Unhandled | Edit::Enter),
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        self.height = area.height.max(1) as usize;
        let (lines, caret) = self.editor.layout(area.width as usize, look.text(Role::Text));
        // The view follows the caret, a line of what is around it in view
        // where there is one.
        if caret.0 < self.top + 1 {
            self.top = caret.0.saturating_sub(1);
        } else if caret.0 + 2 > self.top + self.height {
            self.top = (caret.0 + 2).saturating_sub(self.height);
        }
        self.top = self.top.min(lines.len().saturating_sub(1));
        let layout = text::Layout::default();
        let buffer = frame.buffer_mut();
        for (row, line) in lines.iter().skip(self.top).take(self.height).enumerate() {
            layout.write_line(buffer, Rect::new(area.x, area.y + row as u16, area.width, 1), line);
        }
        if lines.len() <= 1 && self.editor.text().is_empty() {
            layout.write_line(buffer, Rect::new(area.x, area.y, area.width, 1), &Line::default());
        }
        if caret.0 >= self.top && caret.0 < self.top + self.height {
            frame.set_cursor_position(Position::new(area.x + caret.1 as u16, area.y + (caret.0 - self.top) as u16));
        }
    }
}
