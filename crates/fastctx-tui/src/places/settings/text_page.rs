//! One text of an account on a page of its own: read with its line numbers,
//! written a page at a time, saved by what the page was opened with. A
//! prompt, what a main agent is told of its subagents, a subagent's own
//! prompt.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::paper::{Paper, Papered};
use crate::paint;
use crate::text;
use crate::view::{Ask, Got, Returned, View};

/// The text as it was read, or why it could not be: with whether it may be
/// written here, and what is said over it where it may not.
pub struct Read(pub Result<Text, String>);

pub struct Text {
    pub text: String,
    /// Why it is only read here; none where it may be written.
    pub held: Option<String>,
}

/// What was written was saved, or why not.
pub struct Saved(pub String, pub Result<(), String>);

/// How the page reads its text and saves what was written.
pub struct Ways {
    pub read: Box<dyn Fn() -> Ask>,
    pub save: Box<dyn Fn(String) -> Ask>,
}

pub struct TextPage {
    crumbs: Vec<String>,
    /// Said on the right of the page's name: whose it is.
    whose: String,
    /// What the text's name ends with tells its language.
    file: String,
    /// Said over the text: who reads it.
    about: String,
    /// Said in place of a text that is empty.
    empty: String,
    /// Said once it was saved.
    saved: String,
    /// The most bytes it is saved with, where it has a most.
    most: Option<usize>,
    ways: Ways,
    paper: Option<Paper>,
    held: Option<String>,
    failed: Option<String>,
    said: Option<(String, bool)>,
}

impl TextPage {
    pub fn new(crumbs: Vec<String>, whose: String, file: &str, most: Option<usize>, ways: Ways) -> Self {
        Self {
            crumbs,
            whose,
            file: file.to_string(),
            about: String::new(),
            empty: String::new(),
            saved: String::new(),
            most,
            ways,
            paper: None,
            held: None,
            failed: None,
            said: None,
        }
    }

    /// What is said over the text, in place of an empty one, and once it
    /// was saved.
    pub fn saying(mut self, about: &str, empty: &str, saved: &str) -> Self {
        self.about = about.to_string();
        self.empty = empty.to_string();
        self.saved = saved.to_string();
        self
    }
}

impl View for TextPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![(self.ways.read)()]
    }

    fn typing(&self) -> bool {
        self.paper.as_ref().is_some_and(Paper::typing)
    }

    fn unsaved(&self) -> bool {
        self.paper.as_ref().is_some_and(Paper::unsaved)
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(paper) = &mut self.paper {
            paper.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match got.downcast::<Returned>() {
            Ok(_) => {
                if let Some(paper) = &mut self.paper {
                    paper.returned();
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let got = match got.downcast::<Read>() {
            Ok(read) => {
                match read.0 {
                    Ok(read) => {
                        match &mut self.paper {
                            Some(paper) => paper.set(&read.text),
                            None => {
                                let paper = Paper::new(&self.file, &read.text);
                                self.paper = Some(match self.most {
                                    Some(most) => paper.most(most),
                                    None => paper,
                                });
                            }
                        }
                        self.held = read.held;
                        self.failed = None;
                    }
                    Err(why) => self.failed = Some(why),
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(saved) = got.downcast::<Saved>() else { return Act::Stay };
        let Saved(text, result) = *saved;
        let Some(paper) = &mut self.paper else { return Act::Stay };
        match result {
            Ok(()) => {
                paper.saved(&text);
                self.said = Some((self.saved.clone(), false));
            }
            Err(why) => {
                paper.failed(format!(
                    "{}{}{}",
                    words.prefs_save_failed(),
                    words.colon(),
                    crate::problem::said(&ctx.words, &why)
                ));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        self.said = None;
        let leaves = matches!(key.code, KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q'));
        let Some(paper) = &mut self.paper else {
            return if leaves { Act::Back } else { Act::Stay };
        };
        // Where it is only read, the key that begins writing does nothing.
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if self.held.is_some() && !paper.writing() && plain && key.code == KeyCode::Char('e') {
            return Act::Stay;
        }
        match paper.key(ctx, &key) {
            Papered::Took => Act::Stay,
            Papered::Save(text) => Act::Ask((self.ways.save)(text)),
            Papered::Outside(command) => Act::HandOver(command),
            Papered::Passed if leaves => Act::Back,
            Papered::Passed => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let right = Line::from(Span::styled(self.whose.clone(), look.text(Role::Muted)));
        paint::header(frame.buffer_mut(), parts.header, look, &self.crumbs, &right);
        // Who reads it, or why it is only read here, said over the text.
        let about = match &self.held {
            Some(held) => Line::from(Span::styled(held.clone(), look.text(Role::Caution))),
            None => Line::from(Span::styled(self.about.clone(), look.text(Role::Faint))),
        };
        let body = parts.body;
        paint::line(frame.buffer_mut(), body.x, body.y, body.width, &about, &Line::default(), false, look);
        let under = Rect { y: body.y + 2, height: (body.height + 1).saturating_sub(2), ..body };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        let plain = |frame: &mut Frame, said: String, role: Role| {
            let line = Line::from(Span::styled(said, look.text(role)));
            paint::line(frame.buffer_mut(), under.x, under.y, under.width, &line, &Line::default(), false, look);
        };
        let writes = self.held.is_none();
        match (&mut self.paper, &self.failed) {
            (Some(paper), _) => {
                if paper.text().is_empty() && !paper.writing() && writes && !self.empty.is_empty() {
                    plain(frame, self.empty.clone(), Role::Faint);
                } else {
                    paper.draw(ctx, frame, under);
                }
                keys.extend(paper.keys(ctx).into_iter().filter(|(key, _)| writes || *key != "e"));
                if !paper.writing() {
                    keys.push(("Esc", words.kit_back()));
                }
            }
            (None, Some(why)) => {
                plain(frame, text::first_line(why), Role::Wrong);
                keys.push(("Esc", words.kit_back()));
            }
            (None, None) => {
                plain(frame, words.lines_reading().to_string(), Role::Faint);
                keys.push(("Esc", words.kit_back()));
            }
        }
        let buffer = frame.buffer_mut();
        if let Some((said, bad)) = &self.said {
            let role = if *bad { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
