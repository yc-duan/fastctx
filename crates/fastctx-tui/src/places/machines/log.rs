//! The hub's record of changes to machines and accounts, as one of this
//! computer's accounts may read it: who asked, from which device, what
//! changed, and whether it was done; the newest first, earlier ones read a
//! page at a time. Beside the list, the change chosen in full.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::machine_log::{self, Outcome, Record};
use fastctx_types::{AccountName, HubName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Sheet, field, quiet, wrong};
use crate::paint::Row;
use crate::text;
use crate::view::{Ask, Got, View};

/// The records shown: those a line can say.
fn listed<'a>(records: &'a [Record], ctx: &Ctx) -> Vec<(&'a Record, String)> {
    records.iter().filter_map(|record| ctx.words.log_said(&record.action).map(|said| (record, said))).collect()
}

/// What came back for the account at a place among those listed.
struct Came(usize, Result<machine_log::Page, String>);

enum Reading {
    Idle,
    Busy,
    Failed(String),
}

pub struct LogPage {
    /// This computer's accounts, by their hub's name.
    logins: Vec<(HubName, AccountName)>,
    chosen: usize,
    records: Vec<Record>,
    next: Option<u64>,
    reading: Reading,
    list: List,
}

impl LogPage {
    pub fn new(ctx: &Ctx) -> Self {
        let logins = ctx
            .world
            .as_ref()
            .map(|world| {
                world
                    .accounts
                    .hubs
                    .iter()
                    .flat_map(|hub| hub.logins.iter().map(|account| (hub.name.clone(), account.clone())))
                    .collect()
            })
            .unwrap_or_default();
        Self { logins, chosen: 0, records: Vec::new(), next: None, reading: Reading::Idle, list: List::default() }
    }

    /// Reads the page older than what is shown, for the account chosen.
    fn read(&mut self) -> Vec<Ask> {
        let Some((hub, account)) = self.logins.get(self.chosen).cloned() else { return Vec::new() };
        let before = if self.records.is_empty() { None } else { self.next };
        let chosen = self.chosen;
        self.reading = Reading::Busy;
        vec![Ask::new(move |world| async move {
            Came(chosen, world.machine_log(hub, account, before).await.map_err(|error| error.to_string()))
        })]
    }

    /// The chosen change in full.
    fn whole(ctx: &Ctx, record: &Record, said: &str, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows: Vec<Row> =
            text::wrap_plain(said, look.text(Role::Text), width).into_iter().map(Row::new).collect();
        rows.push(Row::blank());
        let actor = &record.actor;
        let mut by: Vec<String> =
            [actor.account.as_ref().map(ToString::to_string), actor.member.as_ref().map(ToString::to_string)]
                .into_iter()
                .flatten()
                .collect();
        if !actor.authenticated {
            by.push(words.log_unverified().to_string());
        }
        if !by.is_empty() {
            rows.push(field(ctx, words.log_by(), plain(by.join(words.listed()))));
        }
        if let Some(peer) = actor.peer {
            rows.push(field(ctx, words.log_from(), plain(peer.to_string())));
        }
        let at = record.at.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M:%S").to_string();
        rows.push(field(ctx, words.log_at(), plain(at)));
        match &record.outcome {
            Outcome::Done => {
                rows.push(field(ctx, words.log_outcome(), vec![Span::styled(words.log_done(), look.text(Role::Alive))]))
            }
            // The hub's reason, read whole.
            Outcome::Refused { reason } => {
                let said = words.log_refused(reason);
                for (at, line) in
                    text::wrap_plain(&said, look.text(Role::Wrong), width.saturating_sub(11)).into_iter().enumerate()
                {
                    if at == 0 {
                        rows.push(field(ctx, words.log_outcome(), line.spans));
                    } else {
                        let mut spans = vec![Span::raw(" ".repeat(11))];
                        spans.extend(line.spans);
                        rows.push(Row::new(Line::from(spans)));
                    }
                }
            }
        }
        rows
    }
}

impl View for LogPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.read()
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        let Came(chosen, page) = *came;
        if chosen != self.chosen {
            return Act::Stay;
        }
        match page {
            Ok(page) => {
                self.records.extend(page.records);
                self.next = page.next_before;
                self.reading = Reading::Idle;
            }
            Err(why) => self.reading = Reading::Failed(why),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let shown = listed(&self.records, ctx).len();
        let earlier = usize::from(self.next.is_some() && matches!(self.reading, Reading::Idle));
        if self.list.key(&key, shown + earlier) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter if earlier == 1 && self.list.selected == shown => {
                Act::All(self.read().into_iter().map(Act::Ask).collect())
            }
            KeyCode::Char('[' | ']') if self.logins.len() > 1 => {
                let count = self.logins.len();
                self.chosen = if key.code == KeyCode::Char(']') {
                    (self.chosen + 1) % count
                } else {
                    (self.chosen + count - 1) % count
                };
                self.records.clear();
                self.next = None;
                self.list = List::default();
                Act::All(self.read().into_iter().map(Act::Ask).collect())
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let shown = listed(&self.records, ctx);
        let width = crate::pages::width_beside(area);
        let mut rows = Vec::new();
        for (item, (record, said)) in shown.iter().enumerate() {
            let done = matches!(record.outcome, Outcome::Done);
            let when = crate::words::clock(record.at, ctx.now);
            let room = width.saturating_sub(text::width(&when) + 4);
            let left = Line::from(vec![
                Span::styled(crate::transcript::DOT, look.text(if done { Role::Alive } else { Role::Wrong })),
                Span::raw(" "),
                Span::styled(text::fit(said, room), look.text(if done { Role::Text } else { Role::Muted })),
            ]);
            rows.push(Row::new(left).right(Line::from(Span::styled(when, look.text(Role::Faint)))).item(item));
        }
        match &self.reading {
            Reading::Busy => rows.push(Row::new(quiet(ctx, words.machines_reading()))),
            Reading::Failed(why) => rows.push(Row::new(wrong(ctx, words.machines_unread(&text::first_line(why))))),
            Reading::Idle if self.next.is_some() => {
                rows.push(Row::new(quiet(ctx, format!("{} …", words.log_earlier()))).item(shown.len()));
            }
            Reading::Idle if shown.is_empty() => rows.push(Row::new(quiet(ctx, words.log_empty()))),
            Reading::Idle => {}
        }
        let earlier = usize::from(self.next.is_some() && matches!(self.reading, Reading::Idle));
        self.list.clamp(shown.len() + earlier);
        let beside = match (shown.get(self.list.selected), crate::pages::sheet_width(area)) {
            (Some((record, said)), Some(width)) => Self::whole(ctx, record, said, width),
            _ => Vec::new(),
        };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if earlier == 1 && self.list.selected == shown.len() {
            keys.push(("Enter", words.log_earlier()));
        }
        if self.logins.len() > 1 {
            keys.push(("[ ]", words.log_account()));
        }
        keys.push(("Esc", words.kit_back()));
        let right = self
            .logins
            .get(self.chosen)
            .map(|(hub, account)| Line::from(Span::styled(format!("{hub} · {account}"), look.text(Role::Faint))))
            .unwrap_or_default();
        let crumbs = vec![words.machines().to_string(), words.log_title().to_string()];
        let page = Sheet { place: None, crumbs, right, rows, keys, note: None };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
    }
}
