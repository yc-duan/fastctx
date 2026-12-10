//! Authorizing one of the account's MCP servers with OAuth: the machine
//! that reaches it begins the authorization and gives the address to open;
//! the browser comes back to that machine, or, where the browser is on
//! another, the address it came back to is handed to the machine from here.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::MachineName;
use fastctx_types::mcp::{ListedServer, McpCall, McpReply};
use fastctx_types::mcp_bridge::AuthState;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::Who;
use super::mcp::ask;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::editor::Editor;
use crate::kit::{copy, outside};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};

/// How often the list is read while the browser is away.
const LOOK_EVERY: Duration = Duration::from_secs(2);

enum Stage {
    Opening,
    Waiting {
        machine: MachineName,
        url: String,
        /// The address the browser came back to, where it is pasted.
        pasted: Editor,
        finishing: bool,
        why: Option<String>,
    },
    Done,
    Failed(String),
}

/// What came for a beginning, by its number.
enum Came {
    Began(u32, Result<(MachineName, String), String>),
    Looked(u32, Option<AuthState>),
    Finished(u32, Result<(), String>),
}

pub struct AuthPage {
    crumbs: Vec<String>,
    who: Who,
    name: String,
    stage: Stage,
    /// Which beginning the page shows: what an earlier one answers is let
    /// go.
    round: u32,
    said: Option<(String, bool)>,
}

impl AuthPage {
    pub(super) fn new(mut crumbs: Vec<String>, who: Who, name: String) -> Self {
        crumbs.push(name.clone());
        Self { crumbs, who, name, stage: Stage::Opening, round: 0, said: None }
    }

    fn begin(&mut self) -> Ask {
        self.round += 1;
        self.stage = Stage::Opening;
        self.said = None;
        let (who, name, round) = (self.who.clone(), self.name.clone(), self.round);
        Ask::new(move |world| async move {
            let began = match ask(&world, &who, McpCall::Authorize { name, callback: None }).await {
                Ok(McpReply::Authorizing { machine, url, .. }) => Ok((machine, url)),
                Ok(other) => Err(format!("{other:?}")),
                Err(why) => Err(why),
            };
            Came::Began(round, began)
        })
    }

    /// Hands the machine the address the browser came back to.
    fn finish(&mut self, ctx: &Ctx) -> Act {
        let Stage::Waiting { pasted, finishing, why, .. } = &mut self.stage else { return Act::Stay };
        if *finishing {
            return Act::Stay;
        }
        let callback = pasted.text().trim().to_string();
        if callback.is_empty() {
            *why = Some(ctx.words.mcp_auth_elsewhere().to_string());
            return Act::Stay;
        }
        *finishing = true;
        *why = None;
        let (who, name, round) = (self.who.clone(), self.name.clone(), self.round);
        Act::Ask(Ask::new(move |world| async move {
            let finished = match ask(&world, &who, McpCall::Authorize { name, callback: Some(callback) }).await {
                Ok(McpReply::Authorized { .. }) => Ok(()),
                Ok(other) => Err(format!("{other:?}")),
                Err(why) => Err(why),
            };
            Came::Finished(round, finished)
        }))
    }
}

impl View for AuthPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.begin()]
    }

    /// While the browser is away the list is read, to see the authorization
    /// end on the server's machine.
    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || !matches!(self.stage, Stage::Waiting { finishing: false, .. }) {
            return Vec::new();
        }
        let (who, name, round) = (self.who.clone(), self.name.clone(), self.round);
        vec![Sub::new(format!("mcp-auth:{round}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(LOOK_EVERY).await;
                let auth = match ask(&world, &who, McpCall::List).await {
                    Ok(McpReply::Listed { servers }) => {
                        servers.into_iter().find(|listed| listed.name == name).and_then(|listed| match listed.server {
                            ListedServer::Command { bridge, .. } => bridge.map(|said| said.auth),
                            _ => None,
                        })
                    }
                    _ => None,
                };
                if !tell.tell(Came::Looked(round, auth)) {
                    return;
                }
            }
        })]
    }

    fn typing(&self) -> bool {
        matches!(self.stage, Stage::Waiting { .. })
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        if let Stage::Waiting { pasted, finishing: false, why, .. } = &mut self.stage {
            pasted.insert(text::first_line(&text).trim());
            *why = None;
        }
        Act::Stay
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Began(round, began) if round == self.round => {
                self.stage = match began {
                    Ok((machine, url)) => {
                        Stage::Waiting { machine, url, pasted: Editor::single(), finishing: false, why: None }
                    }
                    Err(why) => Stage::Failed(why),
                };
            }
            Came::Looked(round, auth) if round == self.round => {
                if matches!(self.stage, Stage::Waiting { finishing: false, .. }) {
                    match auth {
                        Some(AuthState::Authorized) => self.stage = Stage::Done,
                        // The authorization ended on the machine without it.
                        Some(AuthState::Needed) => self.stage = Stage::Failed(String::new()),
                        _ => {}
                    }
                }
            }
            Came::Finished(round, finished) if round == self.round => {
                self.stage = match finished {
                    Ok(()) => Stage::Done,
                    Err(why) => Stage::Failed(why),
                };
            }
            _ => {}
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match &mut self.stage {
            Stage::Waiting { url, pasted, finishing, why, .. } => match key.code {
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
                        Ok(()) => (words.mcp_auth_opened().to_string(), false),
                        Err(why) => (why, true),
                    });
                    Act::Stay
                }
                _ if *finishing => Act::Stay,
                _ => {
                    pasted.key(&key);
                    *why = None;
                    Act::Stay
                }
            },
            Stage::Failed(_) => match key.code {
                KeyCode::Esc | KeyCode::Backspace => Act::Back,
                KeyCode::Enter | KeyCode::Char('r') => Act::Ask(self.begin()),
                _ => Act::Stay,
            },
            Stage::Opening | Stage::Done => match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Enter => Act::Back,
                _ => Act::Stay,
            },
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let width = parts.body.width as usize;
        let mut rows: Vec<Row> = Vec::new();
        let mut keys: Vec<(&str, &str)> = Vec::new();
        let mut caret = None;
        let wrap = |rows: &mut Vec<Row>, said: &str, style: Style| {
            rows.extend(text::wrap_plain(said, style, width).into_iter().map(Row::new));
        };
        match &self.stage {
            Stage::Opening => {
                wrap(&mut rows, words.mcp_auth_opening(), look.text(Role::Faint));
                keys.push(("Esc", words.kit_back()));
            }
            Stage::Waiting { machine, url, pasted, finishing, why } => {
                wrap(&mut rows, &words.mcp_auth_said(machine.as_str()), look.text(Role::Muted));
                rows.push(Row::blank());
                wrap(&mut rows, url, look.text(Role::Link));
                rows.push(Row::blank());
                wrap(&mut rows, words.mcp_auth_elsewhere(), look.text(Role::Faint));
                // The end of what was pasted is shown where it is longer
                // than the line.
                let room = width.saturating_sub(3).max(1);
                let mut shown = pasted.text().to_string();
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
                match (finishing, why) {
                    (true, _) => wrap(&mut rows, words.mcp_auth_finishing(), look.text(Role::Faint)),
                    (false, Some(why)) => wrap(&mut rows, why, look.text(Role::Wrong)),
                    (false, None) => wrap(&mut rows, words.mcp_auth_waiting(), look.text(Role::Faint)),
                }
                if !*finishing {
                    keys.push(("Enter", words.mcp_auth_finish()));
                }
                keys.push(("Ctrl+Y", words.mcp_auth_copy()));
                if !outside::remote() {
                    keys.push(("Ctrl+O", words.mcp_auth_open()));
                }
                keys.push(("Esc", words.kit_back()));
            }
            Stage::Done => {
                rows.push(Row::new(Span::styled(words.mcp_auth_done(), look.text(Role::Text))));
                keys.push(("Enter", words.kit_back()));
            }
            Stage::Failed(why) => {
                rows.push(Row::new(Span::styled(words.mcp_auth_failed(), look.text(Role::Wrong))));
                if !why.is_empty() {
                    rows.push(Row::blank());
                    wrap(&mut rows, why, look.text(Role::Wrong));
                }
                keys.push(("Enter", words.mcp_auth_again()));
                keys.push(("Esc", words.kit_back()));
            }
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
