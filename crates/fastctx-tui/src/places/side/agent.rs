//! What one of the agents a conversation's host ran beside it did, read as
//! a conversation: what it was told, its steps, what it said. Read again
//! while it still works.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::access::Written;
use fastctx_types::collaboration::NativeAgent;
use fastctx_types::session::{AgentActivity, AgentWindow};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use super::team::{self, Standing};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::places::events::Events;
use crate::view::{Got, Sub, View};
use crate::{paint, text};

struct Came(u64, Result<Box<AgentActivity>, String>);

pub struct AgentPage {
    of: Of,
    id: String,
    /// Its name, or what it was asked.
    named: String,
    /// It worked when the page opened: what it did is read again.
    working: bool,
    events: Events,
    window: AgentWindow,
    request: u64,
    earlier: Option<AgentWindow>,
    later: Option<AgentWindow>,
    read: bool,
    failed: Option<String>,
}

impl AgentPage {
    pub fn new(of: Of, agent: &NativeAgent) -> Self {
        let named = agent
            .name
            .clone()
            .or_else(|| agent.task.as_deref().map(text::first_line))
            .filter(|named| !named.trim().is_empty())
            .unwrap_or_else(|| agent.id.clone());
        Self {
            of,
            id: agent.id.clone(),
            named,
            working: team::agent(agent) == Standing::Working,
            events: Events::new(None),
            window: AgentWindow::Latest,
            request: 0,
            earlier: None,
            later: None,
            read: false,
            failed: None,
        }
    }
}

impl View for AgentPage {
    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let resident = self.of.address.resident.clone();
        let machine = Written::from(&self.of.address.machine);
        let (agent, working) = (self.id.clone(), self.working);
        let (window, request) = (self.window, self.request);
        vec![Sub::new(format!("agent:{agent}:{request}"), move |world, tell| async move {
            loop {
                let did = world.agent_page(resident.clone(), machine.clone(), agent.clone(), window).await;
                let failed = did.is_err();
                if !tell.tell(Came(request, did.map(Box::new).map_err(|error| error.to_string()))) {
                    return;
                }
                // Only the live end follows subsequent work.
                if window != AgentWindow::Latest || (!working && !failed) {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        if came.0 != self.request {
            return Act::Stay;
        }
        match came.1 {
            Ok(did) => {
                self.read = true;
                self.failed = did.unavailable;
                self.earlier = did.earlier;
                self.later = did.later;
                self.events.set(None, did.events);
            }
            Err(why) => {
                if !self.read {
                    self.failed = Some(why);
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, _ctx: &Ctx, key: KeyEvent) -> Act {
        let window = match key.code {
            KeyCode::Char('[') => self.earlier,
            KeyCode::Char(']') => self.later,
            KeyCode::Char('L') => Some(AgentWindow::Latest),
            _ => None,
        };
        if let Some(window) = window {
            self.request += 1;
            self.window = window;
            self.earlier = None;
            self.later = None;
            self.read = false;
            self.failed = None;
            self.events.set(None, Vec::new());
            self.events.start_at(!matches!(window, AgentWindow::Later { .. }));
            return Act::Stay;
        }
        if self.events.key(&key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(text::fit(&self.named, 40));
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &crumbs, &Line::default());
        if self.events.is_empty() {
            let said = match (&self.failed, self.read) {
                (Some(why), _) => Line::from(Span::styled(
                    format!("{}{}{}", words.team_agent_unreadable(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                )),
                (None, true) => {
                    Line::from(Span::styled(words.pick("暂无活动", "No activity yet"), look.text(Role::Faint)))
                }
                (None, false) => Line::from(Span::styled(words.lines_reading(), look.text(Role::Faint))),
            };
            paint::line(buffer, parts.body.x, parts.body.y, parts.body.width, &said, &Line::default(), false, look);
        } else {
            self.events.draw(ctx, buffer, parts.body);
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.earlier.is_some() {
            keys.push(("[", words.pick("更早", "Earlier")));
        }
        if self.later.is_some() {
            keys.push(("]", words.pick("更晚", "Later")));
        }
        if self.window != AgentWindow::Latest {
            keys.push(("L", words.pick("最新", "Latest")));
        }
        if self.events.has_tools() {
            keys.push(("Ctrl+O", words.key_details(self.events.details())));
        }
        keys.push(("Esc", words.kit_back()));
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
