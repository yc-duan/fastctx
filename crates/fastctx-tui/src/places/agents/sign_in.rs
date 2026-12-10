//! Signing an Antigravity login in from this terminal: the login's machine
//! starts the login's own sign-in and gives the link it shows; the account
//! is chosen in any browser, and the code the page then shows, or the
//! address it landed on, is handed back to that same sign-in. The code goes
//! to that machine alone and is kept nowhere: not on this page once it
//! closes either.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::sign_in::{OneTimeCode, SignIn, SignInStep};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};

use super::Key;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::editor::Editor;
use crate::kit::{copy, outside};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// The longest code the machine takes: the address of the page, at most.
const CODE_MOST: usize = 8 * 1024;

enum Stage {
    /// The machine is asked for the link.
    Asking,
    /// The program waits for the code the page at `url` shows.
    Waiting {
        url: String,
        minutes: u32,
        code: Editor,
        finishing: bool,
        why: Option<String>,
    },
    /// Signed in: what the program said of it.
    Done(String),
    Failed(String),
}

/// A step answered: the beginning it belongs to, and how it went.
struct Stepped {
    begun: u32,
    answer: Result<SignIn, String>,
}

/// A step whose outcome no one waits for.
struct Left;

pub struct SignInPage {
    crumbs: Vec<String>,
    key: Key,
    /// The login's workbench is open: signed in, its limits are read again.
    workbench: bool,
    stage: Stage,
    /// Which beginning the page shows: a later one stands over an earlier.
    begun: u32,
    /// The attempt the machine waits with, until it is done or ended.
    attempt: Option<String>,
    said: Option<(String, bool)>,
}

impl SignInPage {
    pub fn new(mut crumbs: Vec<String>, key: Key, workbench: bool, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self { crumbs, key, workbench, stage: Stage::Asking, begun: 0, attempt: None, said: None }
    }

    fn step(&self, step: SignInStep) -> Ask {
        let (key, begun) = (self.key.clone(), self.begun);
        Ask::new(move |world| async move {
            let answer = world.sign_in_agent_login(key.written(), key.agent, key.dir, step).await;
            Stepped { begun, answer: answer.map_err(|error| error.to_string()) }
        })
    }

    /// Ends `attempt` on the machine, whatever comes of that.
    fn cancel(&self, attempt: String) -> Ask {
        let key = self.key.clone();
        Ask::new(move |world| async move {
            let step = SignInStep::Cancel { attempt: Some(attempt) };
            let _ = world.sign_in_agent_login(key.written(), key.agent, key.dir, step).await;
            Left
        })
    }

    /// Begins anew: the attempt that waits ends first.
    fn begin(&mut self) -> Vec<Ask> {
        let mut asks = Vec::new();
        if let Some(attempt) = self.attempt.take() {
            asks.push(self.cancel(attempt));
        }
        self.begun += 1;
        self.stage = Stage::Asking;
        self.said = None;
        asks.push(self.step(SignInStep::Begin));
        asks
    }

    /// Hands the machine what was typed, once it is a code or an address.
    fn finish(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        let Some(attempt) = self.attempt.clone() else { return Act::Stay };
        let Stage::Waiting { code, finishing, why, .. } = &mut self.stage else { return Act::Stay };
        if *finishing {
            return Act::Stay;
        }
        let typed = code.text().trim().to_string();
        if typed.is_empty() {
            *why = Some(words.sign_in_code_needed().to_string());
            return Act::Stay;
        }
        if typed.len() > CODE_MOST || typed.contains(['\r', '\n']) {
            *why = Some(words.sign_in_code_wrong().to_string());
            return Act::Stay;
        }
        // What was typed is not shown again once it went to the machine.
        code.clear();
        *finishing = true;
        *why = None;
        Act::Ask(self.step(SignInStep::Finish { code: OneTimeCode(typed), attempt: Some(attempt) }))
    }
}

impl View for SignInPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.begin()
    }

    /// Closed, the attempt that waits ends.
    fn left(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.begun += 1;
        self.attempt.take().map(|attempt| self.cancel(attempt)).into_iter().collect()
    }

    fn typing(&self) -> bool {
        matches!(self.stage, Stage::Waiting { .. })
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Stage::Waiting { code, finishing: false, why, .. } = &mut self.stage {
            code.insert(text::first_line(&pasted).trim());
            *why = None;
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(stepped) = got.downcast::<Stepped>() else { return Act::Stay };
        let Stepped { begun, answer } = *stepped;
        // Closed or begun again meanwhile: what that beginning started ends.
        if begun != self.begun {
            return match answer {
                Ok(SignIn::Waiting { attempt, .. }) => Act::Ask(self.cancel(attempt)),
                _ => Act::Stay,
            };
        }
        let finishing = matches!(self.stage, Stage::Waiting { finishing: true, .. });
        self.said = None;
        self.stage = match answer {
            Ok(SignIn::Waiting { url, minutes, attempt }) if !finishing => {
                self.attempt = Some(attempt);
                Stage::Waiting { url, minutes, code: Editor::single(), finishing: false, why: None }
            }
            Ok(SignIn::Done { said }) => {
                // The machine waits with this attempt no longer.
                self.attempt = None;
                Stage::Done(said)
            }
            // Otherwise it may still wait, as when the finish never reached
            // it: closing, or beginning again, ends it.
            Ok(_) if finishing => Stage::Failed(words.sign_in_not_done().to_string()),
            Ok(_) => Stage::Failed(words.sign_in_no_link().to_string()),
            Err(why) => Stage::Failed(crate::problem::said(&ctx.words, &why)),
        };
        if matches!(self.stage, Stage::Done(_)) && self.workbench {
            let key = self.key.clone();
            return Act::Ask(Ask::new(move |world| async move {
                let _ = world.read_agent_limits(key.written(), key.agent, key.dir).await;
                Left
            }));
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match &mut self.stage {
            Stage::Waiting { url, code, finishing, why, .. } => match key.code {
                KeyCode::Esc => Act::Back,
                KeyCode::Enter => self.finish(ctx),
                KeyCode::Char('y') if control => {
                    self.said = Some(match copy::copy(url) {
                        copy::Copied::Here => (words.copied_here().to_string(), false),
                        copy::Copied::Terminal => (words.copied_terminal().to_string(), false),
                        copy::Copied::Not(why) => (format!("{}{}{why}", words.not_copied(), words.colon()), true),
                    });
                    Act::Stay
                }
                // A browser opened here is of no use to a user who reaches
                // this computer from another.
                KeyCode::Char('o') if control && !outside::remote() => {
                    self.said = Some(match outside::open_link(url) {
                        Ok(()) => (words.sign_in_opened().to_string(), false),
                        Err(why) => (why, true),
                    });
                    Act::Stay
                }
                _ if *finishing => Act::Stay,
                _ => {
                    code.key(&key);
                    *why = None;
                    Act::Stay
                }
            },
            Stage::Failed(_) => match key.code {
                KeyCode::Esc | KeyCode::Backspace => Act::Back,
                KeyCode::Enter | KeyCode::Char('r') => Act::All(self.begin().into_iter().map(Act::Ask).collect()),
                _ => Act::Stay,
            },
            Stage::Asking | Stage::Done(_) => match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Enter => Act::Back,
                _ => Act::Stay,
            },
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let parts = paint::frame(area);
        let width = parts.body.width as usize;
        let mut rows: Vec<Row> = Vec::new();
        let mut keys: Vec<(&str, &str)> = Vec::new();
        // Where the field is, and how much of what was typed it shows.
        let mut caret = None;
        match &self.stage {
            Stage::Asking => rows.push(Row::new(Span::styled(words.sign_in_asking(), faint))),
            Stage::Waiting { url, minutes, code, finishing, why } => {
                rows.extend(text::wrap_plain(words.sign_in_lead(), muted, width).into_iter().map(Row::new));
                rows.push(Row::blank());
                rows.extend(text::wrap_plain(url, look.text(Role::Text), width).into_iter().map(Row::new));
                rows.push(Row::blank());
                rows.push(Row::new(Span::styled(words.sign_in_code(), muted)));
                // The end of what was typed is shown where it is longer than
                // the line.
                let room = width.saturating_sub(3).max(1);
                let typed = code.text();
                let mut shown: String = typed.to_string();
                while text::width(&shown) > room {
                    let cut = shown.chars().next().map_or(1, char::len_utf8);
                    shown.drain(..cut);
                }
                if !*finishing {
                    caret = Some((rows.len(), 2 + text::width(&shown)));
                }
                rows.push(Row::new(Line::from(vec![
                    Span::styled("› ", look.text(Role::Accent)),
                    Span::styled(shown, look.text(Role::Text)),
                ])));
                rows.push(Row::blank());
                if *finishing {
                    rows.push(Row::new(Span::styled(words.sign_in_finishing(), faint)));
                } else if let Some(why) = why {
                    rows.extend(text::wrap_plain(why, look.text(Role::Wrong), width).into_iter().map(Row::new));
                } else {
                    rows.extend(
                        text::wrap_plain(&words.sign_in_hint(*minutes), faint, width).into_iter().map(Row::new),
                    );
                }
                if !*finishing {
                    keys.push(("Enter", words.sign_in_finish()));
                }
                keys.push(("Ctrl+Y", words.sign_in_copy()));
                if !outside::remote() {
                    keys.push(("Ctrl+O", words.sign_in_open()));
                }
                keys.push(("Esc", words.kit_cancel()));
            }
            Stage::Done(said) => {
                rows.push(Row::new(Span::styled(words.sign_in_done(), look.text(Role::Text))));
                rows.push(Row::blank());
                rows.extend(text::wrap_plain(said, faint, width).into_iter().map(Row::new));
                keys.push(("Enter", words.kit_back()));
            }
            Stage::Failed(why) => {
                rows.extend(text::wrap_plain(why, look.text(Role::Wrong), width).into_iter().map(Row::new));
                keys.push(("Enter", words.sign_in_again()));
                keys.push(("Esc", words.kit_back()));
            }
        }
        if !matches!(self.stage, Stage::Waiting { .. } | Stage::Failed(_) | Stage::Done(_)) {
            keys.push(("Esc", words.kit_back()));
        }
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &self.crumbs, &Line::default());
        let top = rows.len().saturating_sub(parts.body.height as usize);
        paint::rows(buffer, parts.body, &rows, top, None, look);
        if let Some((said, bad)) = &self.said {
            let role = if *bad { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
        if let Some((row, column)) = caret
            && row >= top
        {
            frame.set_cursor_position(Position::new(parts.body.x + column as u16, parts.body.y + (row - top) as u16));
        }
    }
}
