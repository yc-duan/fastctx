//! One sentinel a conversation left watching: what it waits for, how it
//! stands, when it next looks or wakes, and what it did each time it woke,
//! read as a conversation is. It is withdrawn from here after being asked.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::sentinel_control::{Phase, Record, Reply, Request, Summary};
use fastctx_types::session::SessionEvent;
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::running::{next_alarm, waits_for, watching, withdraw};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Confirm};
use crate::places::events::Events;
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;
use crate::{paint, text};

enum Came {
    /// What it did, as last kept: the latest wakes, or those before
    /// `before`.
    Read {
        before: Option<u64>,
        record: Result<Box<Record>, String>,
    },
    Withdrawn(Result<(), String>),
}

pub struct WatchPage {
    crumbs: Vec<String>,
    summary: Summary,
    /// The version of the record held: read again unchanged, nothing comes.
    version: Option<String>,
    /// Its wakes held, oldest first.
    wakes: Vec<SessionEvent>,
    /// Where older wakes are read from, where there are any.
    older: Option<u64>,
    /// When it next looks or is woken.
    next: Option<i64>,
    events: Events,
    read: bool,
    failed: Option<String>,
    reading_older: bool,
    over: Option<Confirm>,
    said: Option<(String, bool)>,
}

/// Reads what the sentinel `summary` tells of did.
async fn record(
    world: &fastctx_client::World,
    summary: &Summary,
    held: Option<String>,
    before: Option<u64>,
) -> Result<Box<Record>, String> {
    let definition = &summary.definition;
    let request = Request::Record {
        id: definition.id.clone(),
        home: definition.home.clone(),
        generation: definition.generation,
        held,
        before,
    };
    match world.sentinel(Some(definition.hub.clone()), Some(definition.account.clone()), request).await {
        Ok(Reply::Record { record }) => Ok(record),
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

impl WatchPage {
    pub fn new(ctx: &Ctx, mut crumbs: Vec<String>, summary: Summary) -> Self {
        crumbs.push(text::fit(&text::first_line(&waits_for(ctx, &summary)), 40));
        Self {
            crumbs,
            summary,
            version: None,
            wakes: Vec::new(),
            older: None,
            next: None,
            events: Events::new(None),
            read: false,
            failed: None,
            reading_older: false,
            over: None,
            said: None,
        }
    }
}

impl View for WatchPage {
    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let summary = self.summary.clone();
        vec![Sub::new("watch-record", move |world, tell| async move {
            let mut held = None;
            loop {
                let record = record(&world, &summary, held.clone(), None).await;
                if let Ok(record) = &record {
                    held = Some(record.version.clone());
                }
                if !tell.tell(Came::Read { before: None, record }) {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(15)).await;
            }
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Read { before: None, record: Ok(record) } => {
                self.read = true;
                self.failed = None;
                self.next = record.next;
                if let Some(summary) = record.summary {
                    self.summary = *summary;
                }
                if !record.unchanged && self.version.as_ref() != Some(&record.version) {
                    self.version = Some(record.version);
                    // Older wakes read before stay where they were read.
                    if self.older.is_none() || self.wakes.is_empty() {
                        self.older = record.next_before.filter(|_| record.earlier);
                        self.wakes = record.events;
                    } else {
                        // Those before them were read too: what came since
                        // goes after what is held.
                        let last = self.wakes.last().map(|last| last.at);
                        self.wakes
                            .extend(record.events.into_iter().filter(|event| last.is_none_or(|last| event.at > last)));
                    }
                    self.events.set(None, self.wakes.clone());
                }
            }
            Came::Read { before: Some(_), record: Ok(record) } => {
                self.reading_older = false;
                self.said = None;
                self.older = record.next_before.filter(|_| record.earlier);
                let mut wakes = record.events;
                wakes.append(&mut self.wakes);
                self.wakes = wakes;
                self.events.set(None, self.wakes.clone());
            }
            Came::Read { before, record: Err(why) } => {
                if before.is_some() {
                    self.reading_older = false;
                    self.said = Some((crate::problem::said(&ctx.words, &why), true));
                } else if !self.read {
                    self.failed = Some(why);
                }
            }
            Came::Withdrawn(Ok(())) => {
                // Shown as withdrawn at once; its record says so when next read.
                self.summary.phase = Phase::Withdrawn;
                self.next = None;
                self.over = None;
                self.said = Some((words.running_withdrawn().to_string(), false));
            }
            Came::Withdrawn(Err(why)) => match &mut self.over {
                Some(confirm) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(confirm) = &mut self.over {
            match confirm.key(&key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let summary = self.summary.clone();
                    return Act::Ask(Ask::new(
                        move |world| async move { Came::Withdrawn(withdraw(world, &summary).await) },
                    ));
                }
            }
            return Act::Stay;
        }
        if self.events.key(&key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Char('x') if watching(&self.summary.phase) => {
                self.over = Some(Confirm::new(
                    words.running_withdraw_title(),
                    words.running_withdraw_what(),
                    words.running_withdraw(),
                ));
            }
            KeyCode::Char('p') if !self.reading_older => {
                let Some(before) = self.older else { return Act::Stay };
                self.reading_older = true;
                self.said = Some((words.lines_reading().to_string(), false));
                let summary = self.summary.clone();
                return Act::Ask(Ask::new(move |world| async move {
                    Came::Read { before: Some(before), record: record(&world, &summary, None, Some(before)).await }
                }));
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        // How it stands, and when it next looks or wakes.
        let mut facts = vec![words.watch_phase(&self.summary.phase).to_string()];
        let next = self.next.filter(|next| *next > ctx.now.as_millisecond());
        if let Some(next) = next.and_then(|next| Timestamp::from_millisecond(next).ok()) {
            facts.push(words.watch_next(&clock(next, ctx.now)));
        }
        let right = Line::from(Span::styled(facts.join("  ·  "), look.text(Role::Muted)));
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &self.crumbs, &right);
        // What it waits for, in full, then what it tells when it comes.
        let width = parts.body.width as usize;
        let mut head: Vec<Line<'static>> = Vec::new();
        let what = waits_for(ctx, &self.summary);
        head.extend(text::wrap_plain(&what, look.text(Role::Text).add_modifier(Modifier::BOLD), width));
        if let Some(next) = next_alarm(&self.summary, ctx.now) {
            head.push(Line::from(Span::styled(words.watch_wakes_at(&clock(next, ctx.now)), look.text(Role::Muted))));
        }
        if let Some(reason) = self.summary.reason.as_ref().filter(|reason| !reason.trim().is_empty()) {
            head.extend(text::wrap_plain(reason, look.text(Role::Muted), width));
        }
        let head_height = (head.len() as u16).min(parts.body.height / 3);
        for (offset, line) in head.iter().take(head_height as usize).enumerate() {
            let y = parts.body.y + offset as u16;
            paint::line(buffer, parts.body.x, y, parts.body.width, line, &Line::default(), false, look);
        }
        let body = Rect {
            y: parts.body.y + head_height + 1,
            height: parts.body.height.saturating_sub(head_height + 1),
            ..parts.body
        };
        if self.events.is_empty() {
            let said = match (&self.failed, self.read) {
                (Some(why), _) => Line::from(Span::styled(
                    format!("{}{}{}", words.watch_unreadable(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                )),
                (None, true) => Line::from(Span::styled(words.watch_nothing(), look.text(Role::Faint))),
                (None, false) => Line::from(Span::styled(words.lines_reading(), look.text(Role::Faint))),
            };
            paint::line(buffer, body.x, body.y, body.width, &said, &Line::default(), false, look);
        } else {
            self.events.draw(ctx, buffer, body);
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.older.is_some() {
            keys.push(("p", words.watch_older()));
        }
        if self.events.has_tools() {
            keys.push(("Ctrl+O", words.key_details(self.events.details())));
        }
        if watching(&self.summary.phase) {
            keys.push(("x", words.running_withdraw()));
        }
        keys.push(("Esc", words.kit_back()));
        if let Some((said, wrong)) = &self.said {
            let role = if *wrong { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
        if let Some(confirm) = &mut self.over {
            confirm.draw(ctx, frame, area);
        }
    }
}
