//! One text read and written in place: shown with its line numbers until it
//! is being changed, then written a page at a time. The page that holds it
//! saves what was written; the paper leaves it after asking where it was
//! changed, or hands it to the user's own editor and takes back what that
//! wrote.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::calls::HostCommand;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::doc::Doc;
use super::outside;
use super::panel::{Answer, Confirm};
use super::viewer::{Read, Viewer};
use crate::app::Ctx;
use crate::design::Role;
use crate::paint;

/// What a key did to a paper.
pub enum Papered {
    /// The key was not one it knows: its owner may.
    Passed,
    Took,
    /// What was written is to be saved.
    Save(String),
    /// The terminal goes to the user's own editor: once it exits, the page
    /// tells the paper (`returned`).
    Outside(HostCommand),
}

pub struct Paper {
    /// What the text is named like: its ending tells its language.
    name: String,
    viewer: Viewer,
    /// The text as it was read, or last saved.
    kept: String,
    writing: Option<Doc>,
    /// The file the user's editor has it in.
    outside: Option<PathBuf>,
    saving: bool,
    discard: Option<Confirm>,
    /// The most bytes it may be saved with.
    most: Option<usize>,
    said: Option<(String, bool)>,
}

impl Paper {
    pub fn new(name: &str, text: &str) -> Self {
        Self {
            name: name.to_string(),
            viewer: Viewer::new(name, text),
            kept: text.to_string(),
            writing: None,
            outside: None,
            saving: false,
            discard: None,
            most: None,
            said: None,
        }
    }

    /// It is saved with `bytes` at most.
    pub fn most(mut self, bytes: usize) -> Self {
        self.most = Some(bytes);
        self
    }

    /// The text as it was read again; while it is being written, what is
    /// written stays.
    pub fn set(&mut self, text: &str) {
        if self.writing.is_none() && self.kept != text {
            self.kept = text.to_string();
            self.viewer.retext(&self.name, text);
        }
    }

    pub fn text(&self) -> &str {
        &self.kept
    }

    pub fn writing(&self) -> bool {
        self.writing.is_some()
    }

    /// Whether something written is not saved.
    pub fn unsaved(&self) -> bool {
        self.writing.as_ref().is_some_and(Doc::changed)
    }

    /// Whether the keys go to words being typed.
    pub fn typing(&self) -> bool {
        self.writing.is_some() || self.viewer.typing()
    }

    /// Begins writing it.
    pub fn begin(&mut self) {
        if self.writing.is_none() {
            self.writing = Some(Doc::new(&self.kept));
            self.said = None;
        }
    }

    /// What was written was saved as `text`: it is read again.
    pub fn saved(&mut self, text: &str) {
        self.saving = false;
        self.writing = None;
        self.kept = text.to_string();
        self.viewer.retext(&self.name, text);
    }

    /// It could not be saved, and why: what was written stays to be saved
    /// again.
    pub fn failed(&mut self, why: impl Into<String>) {
        self.saving = false;
        self.said = Some((why.into(), true));
    }

    /// The user's editor exited: what it wrote is taken back.
    pub fn returned(&mut self) {
        let (Some(file), Some(doc)) = (self.outside.take(), &mut self.writing) else { return };
        match outside::end(&file) {
            Ok(text) => doc.set(&text),
            Err(error) => self.said = Some((error.to_string(), true)),
        }
    }

    pub fn paste(&mut self, text: &str) {
        match &mut self.writing {
            Some(doc) if !self.saving && self.discard.is_none() => doc.paste(text),
            Some(_) => {}
            None => self.viewer.paste(text),
        }
    }

    pub fn key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Papered {
        let words = &ctx.words;
        if let Some(confirm) = &mut self.discard {
            match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.discard = None,
                Answer::Go => {
                    self.discard = None;
                    self.writing = None;
                }
            }
            return Papered::Took;
        }
        let Some(doc) = &mut self.writing else {
            if self.viewer.key(ctx, key) == Read::Took {
                return Papered::Took;
            }
            let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            if plain && key.code == KeyCode::Char('e') {
                self.begin();
                return Papered::Took;
            }
            return Papered::Passed;
        };
        if self.saving {
            return Papered::Took;
        }
        self.said = None;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                if doc.changed() {
                    self.discard = Some(Confirm::new(words.kit_discard_title(), "", words.kit_discard()).grave());
                } else {
                    self.writing = None;
                }
            }
            KeyCode::Char('s') if control => {
                let text = doc.text().to_string();
                if self.most.is_some_and(|most| text.len() > most) {
                    self.said = Some((words.kit_too_long().to_string(), true));
                } else {
                    self.saving = true;
                    return Papered::Save(text);
                }
            }
            KeyCode::Char('e') if control => match outside::begin(doc.text(), &self.name) {
                Ok((file, command)) => {
                    self.outside = Some(file);
                    return Papered::Outside(command);
                }
                Err(error) => self.said = Some((error.to_string(), true)),
            },
            _ => {
                doc.key(key);
            }
        }
        Papered::Took
    }

    /// The keys it answers, for the foot of the page that holds it.
    pub fn keys(&self, ctx: &Ctx) -> Vec<(&'static str, &'static str)> {
        let words = &ctx.words;
        if self.writing.is_some() {
            return vec![("Ctrl+S", words.kit_save()), ("Ctrl+E", words.kit_outside()), ("Esc", words.kit_cancel())];
        }
        let mut keys = vec![("e", words.kit_edit())];
        keys.extend(self.viewer.keys(ctx));
        keys
    }

    /// Draws the text in `area`; its last row says what the paper has to
    /// say.
    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        match &mut self.writing {
            None => self.viewer.draw(ctx, frame, area),
            Some(doc) => {
                let under = Rect { height: area.height.saturating_sub(1), ..area };
                doc.draw(ctx, frame, under);
                // How much of what it may hold is written, once that nears.
                let used = doc.text().len();
                let said = match (&self.said, self.most) {
                    (Some((said, bad)), _) => Some((said.clone(), *bad)),
                    (None, _) if self.saving => Some((words.kit_working().to_string(), false)),
                    (None, Some(most)) if used * 4 > most * 3 => Some((words.kit_size(used, most), used > most)),
                    _ => None,
                };
                if let Some((said, bad)) = said {
                    let role = if bad { Role::Wrong } else { Role::Faint };
                    let line = Line::from(Span::styled(said, look.text(role)));
                    let y = area.y + area.height.saturating_sub(1);
                    paint::line(frame.buffer_mut(), area.x, y, area.width, &line, &Line::default(), false, look);
                }
            }
        }
        if let Some(confirm) = &mut self.discard {
            // Asked over the whole screen the text is on.
            let screen = frame.area();
            confirm.draw(ctx, frame, screen);
        }
    }
}
