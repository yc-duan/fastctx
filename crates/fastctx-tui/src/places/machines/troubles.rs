//! The alerts of the networks the accounts here are on: what their hubs told
//! of machines, and of the networks themselves, within the week they keep
//! it. A line for each machine with alerts, the networks' own first, each
//! alert a dot on the week's strip in the colour of a fault or a warning.
//! What each of the chosen line's alerts was follows under the list: the
//! strip wants the width a sheet beside it would take.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::MachineName;
use fastctx_types::access::HubId;
use fastctx_types::trouble::{Trouble, TroubleKind};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::machine::MachinePage;
use super::roster::Roster;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Page, Sheet, quiet};
use crate::paint::{self, Row};
use crate::text;
use crate::view::View;

/// The cells of the strip each day takes.
const DAY: usize = 5;
/// The days drawn: the week back from today, whole, and today.
const DAYS: usize = 8;

/// How an alert is drawn: a fault's, a warning's, or one over.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tone {
    Over,
    Warning,
    Fault,
}

fn tone(trouble: &Trouble) -> Tone {
    if trouble.resolved.is_some() {
        return Tone::Over;
    }
    match trouble.kind {
        TroubleKind::Silent | TroubleKind::Stuck | TroubleKind::Outage | TroubleKind::Damaged => Tone::Fault,
        _ => Tone::Warning,
    }
}

fn role(tone: Tone) -> Role {
    match tone {
        Tone::Fault => Role::Wrong,
        Tone::Warning => Role::Caution,
        Tone::Over => Role::Muted,
    }
}

/// The alerts of a machine, or of a network as a whole.
pub(super) struct Told {
    pub label: String,
    pub hub: HubId,
    pub machine: Option<MachineName>,
    /// Newest first.
    pub troubles: Vec<Trouble>,
}

/// Where the days drawn begin and end, and the first day's date.
fn week(now: Timestamp) -> (Timestamp, Timestamp, jiff::civil::Date) {
    let zone = TimeZone::system();
    let today = now.to_zoned(zone).start_of_day().unwrap_or_else(|_| now.to_zoned(TimeZone::UTC));
    let first = today.checked_sub(jiff::Span::new().days(DAYS as i64 - 1)).unwrap_or_else(|_| today.clone());
    let end = today.checked_add(jiff::Span::new().days(1)).unwrap_or_else(|_| today.clone());
    (first.timestamp(), end.timestamp(), first.date())
}

/// What is shown of an earlier hub's telling: the rules a machine broke are
/// a developer's reading, not trouble.
fn shown(trouble: &Trouble) -> bool {
    trouble.kind != TroubleKind::Violations
}

/// The alerts within the days drawn, a line each, the networks' own first,
/// then whichever had trouble last.
pub(super) fn told(ctx: &Ctx) -> Vec<Told> {
    let Some(world) = &ctx.world else { return Vec::new() };
    let (start, end, _) = week(ctx.now);
    let mut lines: Vec<Told> = Vec::new();
    for hub in &world.accounts.hubs {
        for trouble in hub.troubles.iter().filter(|trouble| shown(trouble)) {
            if trouble.at < start || trouble.at >= end {
                continue;
            }
            let at = lines.iter().position(|line| line.hub == hub.hub && line.machine == trouble.machine);
            let at = at.unwrap_or_else(|| {
                let label = trouble.machine.as_ref().map_or_else(|| hub.name.to_string(), ToString::to_string);
                lines.push(Told {
                    label,
                    hub: hub.hub.clone(),
                    machine: trouble.machine.clone(),
                    troubles: Vec::new(),
                });
                lines.len() - 1
            });
            lines[at].troubles.push(trouble.clone());
        }
    }
    for line in &mut lines {
        line.troubles.sort_by(|a, b| b.at.cmp(&a.at));
    }
    let latest = |line: &Told| line.troubles.first().map(|trouble| trouble.at);
    lines.sort_by(|a, b| a.machine.is_some().cmp(&b.machine.is_some()).then_with(|| latest(b).cmp(&latest(a))));
    lines
}

/// How many alerts within the week are not over: what the machines place
/// counts.
pub(super) fn open(ctx: &Ctx) -> usize {
    let Some(world) = &ctx.world else { return 0 };
    let from = ctx.now.checked_sub(jiff::SignedDuration::from_hours(7 * 24)).unwrap_or(ctx.now);
    world
        .accounts
        .hubs
        .iter()
        .flat_map(|hub| hub.troubles.iter())
        .filter(|trouble| shown(trouble) && trouble.resolved.is_none() && trouble.at >= from)
        .count()
}

/// Whether any network here tells alerts at all.
pub(super) fn told_at_all(ctx: &Ctx) -> bool {
    ctx.world.as_ref().is_some_and(|world| world.accounts.hubs.iter().any(|hub| hub.health && !hub.logins.is_empty()))
}

/// The week's strip for `troubles`: a rule, a dot where an alert fell, in
/// the colour of the gravest that fell there.
fn strip(ctx: &Ctx, troubles: &[Trouble]) -> Vec<Span<'static>> {
    let look = &ctx.look;
    let (start, end, first) = week(ctx.now);
    let zone = TimeZone::system();
    let mut cells: Vec<Option<Tone>> = vec![None; DAY * DAYS];
    for trouble in troubles.iter().filter(|trouble| trouble.at >= start && trouble.at < end) {
        let at = trouble.at.to_zoned(zone.clone());
        let day = (at.date() - first).get_days().clamp(0, DAYS as i32 - 1) as usize;
        let cell = day * DAY + (usize::from(at.hour() as u8) * DAY / 24).min(DAY - 1);
        cells[cell] = cells[cell].max(Some(tone(trouble)));
    }
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut run = String::new();
    let mut run_role = Role::Rule;
    for cell in cells {
        let (mark, role) = match cell {
            None => ("━", Role::Rule),
            Some(tone) => (crate::transcript::DOT, role(tone)),
        };
        if role != run_role && !run.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut run), look.text(run_role)));
        }
        run_role = role;
        run.push_str(mark);
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, look.text(run_role)));
    }
    spans
}

/// The days over the strip, each named under its own cells.
fn ruler(ctx: &Ctx) -> Vec<Span<'static>> {
    let words = &ctx.words;
    let (_, _, first) = week(ctx.now);
    let mut said = String::new();
    for day in 0..DAYS {
        let date = first.checked_add(jiff::Span::new().days(day as i64)).unwrap_or(first);
        let name =
            if day + 1 == DAYS { words.troubles_today().to_string() } else { words.troubles_weekday(date.weekday()) };
        said.push_str(&pad(&name, DAY));
    }
    vec![Span::styled(said, ctx.look.text(Role::Faint))]
}

/// `said` followed by spaces to fill `cells`.
fn pad(said: &str, cells: usize) -> String {
    format!("{said}{}", " ".repeat(cells.saturating_sub(text::width(said))))
}

/// What each of `line`'s alerts was, newest first, as rows.
pub(super) fn what(ctx: &Ctx, line: &Told, width: usize) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let mut rows = Vec::new();
    for trouble in &line.troubles {
        let mut said = words.troubles_what(trouble);
        if trouble.resolved.is_some() {
            said = format!("{said}{}", words.troubles_over());
        }
        let when = crate::words::clock(trouble.at, ctx.now);
        let head = Line::from(vec![
            Span::styled(crate::transcript::DOT, look.text(role(tone(trouble)))),
            Span::raw(" "),
            Span::styled(said, look.text(Role::Text)),
        ]);
        rows.push(Row::new(head).right(Line::from(Span::styled(when, look.text(Role::Faint)))));
        let detail = words.troubles_detail(trouble);
        if !detail.is_empty() {
            for wrapped in text::wrap_plain(&detail, look.text(Role::Muted), width.saturating_sub(2)) {
                let mut spans = vec![Span::raw("  ")];
                spans.extend(wrapped.spans);
                rows.push(Row::new(Line::from(spans)));
            }
        }
    }
    rows
}

#[derive(Default)]
pub struct TroublesPage {
    list: List,
}

impl TroublesPage {
    pub fn new() -> Self {
        Self::default()
    }
}

impl View for TroublesPage {
    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let lines = told(ctx);
        if self.list.key(&key, lines.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => {
                let Some(line) = lines.get(self.list.selected) else { return Act::Stay };
                let (Some(machine), Some(world)) = (&line.machine, &ctx.world) else { return Act::Stay };
                let words = &ctx.words;
                let roster = Roster::of(world, words.machines_mine(), words.machines_assisting());
                let seat = roster.seats.into_iter().find(|seat| seat.name == *machine && seat.hub_id == line.hub);
                match seat {
                    Some(seat) => {
                        let crumbs = vec![words.machines().to_string(), words.troubles_title().to_string()];
                        Act::Push(Page::View(Box::new(MachinePage::new(crumbs, seat))))
                    }
                    None => Act::Stay,
                }
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let lines = told(ctx);
        self.list.clamp(lines.len());
        let width = paint::frame(area).body.width as usize;
        let mut rows = Vec::new();
        if lines.is_empty() {
            rows.push(Row::new(quiet(ctx, words.troubles_none())));
        } else {
            let name_width = lines.iter().map(|line| text::width(&line.label)).max().unwrap_or(0).clamp(6, 20) + 2;
            let strip_fits = width >= name_width + 2 + DAY * DAYS + 8;
            if strip_fits {
                let mut spans = vec![Span::raw(" ".repeat(name_width + 2))];
                spans.extend(ruler(ctx));
                rows.push(Row::new(Line::from(spans)));
            }
            for (item, line) in lines.iter().enumerate() {
                let worst = line.troubles.iter().map(tone).max().unwrap_or(Tone::Over);
                let mut spans = vec![
                    Span::styled(crate::transcript::DOT, look.text(role(worst))),
                    Span::raw(" "),
                    Span::styled(pad(&text::fit(&line.label, name_width - 1), name_width), look.text(Role::Text)),
                ];
                if strip_fits {
                    spans.extend(strip(ctx, &line.troubles));
                } else if let Some(newest) = line.troubles.first() {
                    spans.push(Span::styled(words.troubles_what(newest), look.text(Role::Muted)));
                }
                let count = Span::styled(line.troubles.len().to_string(), look.text(Role::Faint));
                rows.push(Row::new(Line::from(spans)).right(Line::from(count)).item(item));
            }
        }
        let chosen = lines.get(self.list.selected);
        if let Some(line) = chosen {
            paint::open_section(&mut rows, paint::section(&line.label, look));
            rows.extend(what(ctx, line, width.min(76)));
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if chosen.is_some_and(|line| line.machine.is_some()) {
            keys.push(("Enter", words.machines_key_details()));
        }
        keys.push(("Esc", words.kit_back()));
        let crumbs = vec![words.machines().to_string(), words.troubles_title().to_string()];
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note: None };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
    }
}
