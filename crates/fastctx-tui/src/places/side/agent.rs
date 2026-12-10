//! What one of the agents a conversation's host ran beside it did, read as
//! a conversation: what it was told, its steps, what it said. Read again
//! while it still works.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::access::Written;
use fastctx_types::collaboration::NativeAgent;
use fastctx_types::session::AgentActivity;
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

struct Came(Result<Box<AgentActivity>, String>);

pub struct AgentPage {
    of: Of,
    id: String,
    /// Its name, or what it was asked.
    named: String,
    /// It worked when the page opened: what it did is read again.
    working: bool,
    events: Events,
    /// How many events were held when last shown.
    held: usize,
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
            held: 0,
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
        vec![Sub::new(format!("agent:{agent}"), move |world, tell| async move {
            loop {
                let did = world.agent_activity(resident.clone(), machine.clone(), agent.clone()).await;
                let failed = did.is_err();
                if !tell.tell(Came(did.map(Box::new).map_err(|error| error.to_string()))) {
                    return;
                }
                // One that ended is read once; one that could not be read
                // is asked for again.
                if !working && !failed {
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
        match came.0 {
            Ok(did) => {
                self.read = true;
                self.failed = did.unavailable.clone();
                if did.events.len() != self.held {
                    self.held = did.events.len();
                    self.events.set(None, did.events);
                }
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
                (None, true) => Line::from(Span::styled(words.watch_nothing(), look.text(Role::Faint))),
                (None, false) => Line::from(Span::styled(words.lines_reading(), look.text(Role::Faint))),
            };
            paint::line(buffer, parts.body.x, parts.body.y, parts.body.width, &said, &Line::default(), false, look);
        } else {
            self.events.draw(ctx, buffer, parts.body);
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.events.has_tools() {
            keys.push(("Ctrl+O", words.key_details(self.events.details())));
        }
        keys.push(("Esc", words.kit_back()));
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
