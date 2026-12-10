//! What an account writes to every agent of a family that works for it:
//! Claude Code reads it as its CLAUDE.md, Codex and Antigravity as their
//! AGENTS.md. Read with its line numbers, written a page at a time.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::mcp::ProfileView;
use fastctx_types::profile::PROMPT_MOST;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::{Who, profile};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::paper::{Paper, Papered};
use crate::paint;
use crate::text;
use crate::view::{Ask, Got, Returned, View};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Claude,
    /// Codex, and Antigravity, which reads what Codex does.
    Codex,
}

impl Family {
    pub fn file(self) -> &'static str {
        match self {
            Family::Claude => "CLAUDE.md",
            Family::Codex => "AGENTS.md",
        }
    }
}

/// The family's prompt as the profile has it: its own where it has one,
/// else the one every agent is given.
pub fn written(view: &ProfileView, family: Family) -> &str {
    let own = view.profile.prompts.as_ref().and_then(|prompts| match family {
        Family::Claude => prompts.claude.as_deref(),
        Family::Codex => prompts.codex.as_deref(),
    });
    own.unwrap_or(&view.profile.prompt)
}

enum Came {
    Profile(Result<Box<ProfileView>, String>),
    /// What was written was saved, or why not.
    Written(String, Result<Box<ProfileView>, String>),
}

pub struct PromptPage {
    crumbs: Vec<String>,
    who: Who,
    family: Family,
    view: Option<Box<ProfileView>>,
    failed: Option<String>,
    paper: Option<Paper>,
    said: Option<(String, bool)>,
}

impl PromptPage {
    pub fn new(mut crumbs: Vec<String>, who: Who, family: Family) -> Self {
        crumbs.push(family.file().to_string());
        Self { crumbs, who, family, view: None, failed: None, paper: None, said: None }
    }

    /// Whether the hub keeps each family's own prompt: an older one writes
    /// it away.
    fn kept(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.kept && view.families)
    }

    fn save(&self, text: String) -> Act {
        let (who, family) = (self.who.clone(), self.family);
        Act::Ask(Ask::new(move |world| async move {
            let written = profile::change(&world, &who, |profile| {
                let prompts = profile.prompts.get_or_insert_with(Default::default);
                match family {
                    Family::Claude => prompts.claude = Some(text.clone()),
                    Family::Codex => prompts.codex = Some(text.clone()),
                }
            })
            .await;
            Came::Written(text, written.map(Box::new))
        }))
    }
}

impl View for PromptPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let who = self.who.clone();
        vec![Ask::new(move |world| async move { Came::Profile(profile::read(&world, &who).await.map(Box::new)) })]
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
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Profile(Ok(view)) => {
                let text = written(&view, self.family).to_string();
                match &mut self.paper {
                    Some(paper) => paper.set(&text),
                    None => self.paper = Some(Paper::new(self.family.file(), &text).most(PROMPT_MOST)),
                }
                self.view = Some(view);
                self.failed = None;
            }
            Came::Profile(Err(why)) => self.failed = Some(why),
            Came::Written(text, Ok(view)) => {
                self.view = Some(view);
                if let Some(paper) = &mut self.paper {
                    paper.saved(&text);
                }
                self.said = Some((words.prompt_saved(self.family).to_string(), false));
            }
            Came::Written(_, Err(why)) => {
                if let Some(paper) = &mut self.paper {
                    let why = format!("{}{}{}", words.prefs_save_failed(), words.colon(), text::first_line(&why));
                    paper.failed(why);
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        self.said = None;
        let kept = self.kept();
        let Some(paper) = &mut self.paper else {
            return match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
                _ => Act::Stay,
            };
        };
        // An older hub takes no change to it: it is only read.
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if !kept && !paper.writing() && plain && key.code == KeyCode::Char('e') {
            return Act::Stay;
        }
        match paper.key(ctx, &key) {
            Papered::Took => Act::Stay,
            Papered::Save(text) => self.save(text),
            Papered::Outside(command) => Act::HandOver(command),
            Papered::Passed => match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
                _ => Act::Stay,
            },
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let kept = self.kept();
        let right =
            Line::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), look.text(Role::Muted)));
        paint::header(frame.buffer_mut(), parts.header, look, &self.crumbs, &right);
        // Who reads it, said over the text.
        let about = if self.view.is_some() && !kept {
            Line::from(Span::styled(words.prompt_older_hub(), look.text(Role::Caution)))
        } else {
            Line::from(Span::styled(words.prompt_reaches(self.family), look.text(Role::Faint)))
        };
        let buffer = frame.buffer_mut();
        paint::line(buffer, parts.body.x, parts.body.y, parts.body.width, &about, &Line::default(), false, look);
        let under = Rect { y: parts.body.y + 2, height: (parts.body.height + 1).saturating_sub(2), ..parts.body };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        match (&mut self.paper, &self.failed) {
            (Some(paper), _) => {
                if paper.text().is_empty() && !paper.writing() && kept {
                    let none = Line::from(Span::styled(words.prompt_none(), look.text(Role::Faint)));
                    paint::line(
                        frame.buffer_mut(),
                        under.x,
                        under.y,
                        under.width,
                        &none,
                        &Line::default(),
                        false,
                        look,
                    );
                } else {
                    paper.draw(ctx, frame, under);
                }
                keys.extend(paper.keys(ctx).into_iter().filter(|(key, _)| kept || *key != "e"));
                if !paper.writing() {
                    keys.push(("Esc", words.kit_back()));
                }
            }
            (None, Some(why)) => {
                let line = Line::from(Span::styled(text::first_line(why), look.text(Role::Wrong)));
                paint::line(frame.buffer_mut(), under.x, under.y, under.width, &line, &Line::default(), false, look);
                keys.push(("Esc", words.kit_back()));
            }
            (None, None) => {
                let line = Line::from(Span::styled(words.lines_reading(), look.text(Role::Faint)));
                paint::line(frame.buffer_mut(), under.x, under.y, under.width, &line, &Line::default(), false, look);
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
