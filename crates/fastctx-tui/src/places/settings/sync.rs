//! How this computer and the account's devices keep up with each hub (the
//! settings' 同步): what this computer has yet to send and whether it is
//! cut off, what the hub holds of the account, and each device as it
//! stands (catching up, not reporting, offline, caught up) with a strip of
//! how far behind it stood over the last day or week. Read again every
//! minute while the page is in front, as the graphical page is.

use std::collections::BTreeSet;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::sync_status::{DeviceSync, LagPoint, LocalSync, SyncStatus};
use fastctx_types::{Call, Reply};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::Who;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Sheet, field, led, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};
use crate::words::Words;

/// How often the page reads again while it is in front.
const AGAIN: Duration = Duration::from_secs(60);
/// Behind by less than this, in milliseconds, a device counts as caught up
/// (`gui/src/app/sync-draw.ts`).
const CAUGHT_UP: u64 = 60_000;
/// The spans the strips cover, in hours.
const SPANS: [u32; 2] = [24, 168];

/// How a login's devices stand, for the span read.
struct Read {
    hours: u32,
    local: LocalSync,
    hub: Option<Box<SyncStatus>>,
    unreached: Option<String>,
}

struct Came {
    at: usize,
    read: Result<Read, String>,
    hours: u32,
}

/// How a device stands, in the order they are listed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    Syncing,
    Silent,
    Away,
    Synced,
}

const ORDER: [Standing; 4] = [Standing::Syncing, Standing::Silent, Standing::Away, Standing::Synced];

fn standing_of(device: &DeviceSync) -> Standing {
    if device.reported.is_none() {
        Standing::Silent
    } else if !device.online {
        Standing::Away
    } else if device.synced {
        Standing::Synced
    } else {
        Standing::Syncing
    }
}

/// The bytes of records a device has yet to take.
fn records(device: &DeviceSync) -> u64 {
    device.left.iter().map(|(_, bytes)| bytes).sum()
}

/// What a device has yet to take, its files too.
fn to_take(device: &DeviceSync) -> u64 {
    records(device) + device.missing_bytes
}

/// What is left, marked where it is at most.
fn left_said(device: &DeviceSync) -> String {
    format!("{}{}", if device.about { "≈ " } else { "" }, text::size(to_take(device)))
}

/// Milliseconds as a span of time.
fn lasted(words: &Words, ms: i64) -> String {
    words.duration((ms.max(0) / 1000) as u64)
}

fn moment(ms: i64, now: Timestamp) -> Timestamp {
    Timestamp::from_millisecond(ms).unwrap_or(now)
}

/// A device the keys may be on: the login it is of, and its name.
#[derive(Clone, PartialEq)]
struct Spot {
    login: usize,
    machine: String,
}

/// A login's devices as they are listed: by how they stand, this computer
/// first among its own, then as the graphical page orders each.
fn listed<'a>(status: &'a SyncStatus, here: &str) -> Vec<(Standing, &'a DeviceSync)> {
    let mut out = Vec::new();
    for standing in ORDER {
        let mut of: Vec<&DeviceSync> = status.devices.iter().filter(|device| standing_of(device) == standing).collect();
        of.sort_by(|a, b| {
            let mine = (b.machine.as_str() == here).cmp(&(a.machine.as_str() == here));
            mine.then_with(|| match standing {
                Standing::Syncing => to_take(b).cmp(&to_take(a)).then(b.behind.cmp(&a.behind)),
                Standing::Away => b.since.cmp(&a.since),
                _ => std::cmp::Ordering::Equal,
            })
            .then_with(|| a.machine.as_str().cmp(b.machine.as_str()))
        });
        out.extend(of.into_iter().map(|device| (standing, device)));
    }
    out
}

/// How far behind a device stood across `from..to`, a cell for each stretch
/// of it: caught up, behind, far behind, offline, or nothing known.
fn strip(ctx: &Ctx, points: &[&LagPoint], from: i64, to: i64, cells: usize) -> Vec<Span<'static>> {
    let look = &ctx.look;
    let span = (to - from).max(1) as f64;
    let mut marks: Vec<(String, Role)> = Vec::new();
    for cell in 0..cells {
        let start = from + (span * cell as f64 / cells as f64) as i64;
        let end = from + (span * (cell + 1) as f64 / cells as f64) as i64;
        let within: Vec<&&LagPoint> = points.iter().filter(|point| point.at >= start && point.at < end).collect();
        // The worst it stood while online within the stretch; else how it
        // stood when last heard of before it.
        let point = within
            .iter()
            .filter(|point| point.online)
            .max_by_key(|point| point.behind)
            .or_else(|| within.first())
            .copied()
            .or_else(|| points.iter().rfind(|point| point.at < start));
        let (mark, role) = match point {
            None => (" ", Role::Rule),
            Some(point) if !point.online => ("·", Role::Faint),
            Some(point) if point.behind < CAUGHT_UP => ("━", Role::Alive),
            Some(point) if point.behind < 10 * CAUGHT_UP => ("━", Role::Caution),
            Some(_) => ("━", Role::Wrong),
        };
        match marks.last_mut() {
            Some((said, last)) if *last == role => said.push_str(mark),
            _ => marks.push((mark.to_string(), role)),
        }
    }
    marks.into_iter().map(|(said, role)| Span::styled(said, look.text(role))).collect()
}

/// `said` cut or filled out to `cells`.
fn padded(said: &str, cells: usize) -> String {
    let fitted = text::fit(said, cells);
    let pad = cells.saturating_sub(text::width(&fitted));
    format!("{fitted}{}", " ".repeat(pad))
}

/// The widths of a device row's columns: its name, two figures, the strip.
struct Columns {
    name: usize,
    first: usize,
    second: usize,
    cells: usize,
}

impl Columns {
    fn of(width: usize, names: usize) -> Self {
        let name = names.clamp(8, 24) + 2;
        let (first, second) = (16, 12);
        let cells = width.saturating_sub(name + first + second + 2).min(24);
        // Too narrow for a strip worth reading: the figures alone.
        if cells < 8 { Self { name, first, second, cells: 0 } } else { Self { name, first, second, cells } }
    }
}

/// What a device row says in its two figures, as the graphical page does.
fn figures(ctx: &Ctx, device: &DeviceSync, standing: Standing, now: i64) -> (String, String) {
    let words = &ctx.words;
    let left = if to_take(device) > 0 { left_said(device) } else { String::new() };
    match standing {
        Standing::Syncing => {
            let first = if left.is_empty() && device.missing_objects > 0 {
                words.sync_file_count(device.missing_objects, &text::size(device.missing_bytes))
            } else {
                left
            };
            let second = if device.behind >= CAUGHT_UP { lasted(words, device.behind as i64) } else { String::new() };
            (first, second)
        }
        Standing::Away => {
            let first = lasted(words, now - device.since.or(device.reported).unwrap_or(now));
            // Nothing left is said only where nothing is known to be left.
            let unknown = device.about || device.unpulled > 0 || (!device.synced && device.missing_objects == 0);
            let second = if !left.is_empty() {
                left
            } else if unknown {
                "–".to_string()
            } else {
                words.sync_nothing_missed().to_string()
            };
            (first, second)
        }
        Standing::Synced if device.unsent_frames > 0 => {
            (words.sync_to_upload(device.unsent_frames, &text::size(device.unsent_bytes)), String::new())
        }
        _ => (String::new(), String::new()),
    }
}

/// What a device is doing and why, in a sentence.
fn why(ctx: &Ctx, device: &DeviceSync, now: i64) -> String {
    let words = &ctx.words;
    let standing = standing_of(device);
    let records = records(device);
    let left = to_take(device);
    let size = left_said(device);
    let since = lasted(words, now - device.since.or(device.reported).unwrap_or(now));
    match standing {
        Standing::Silent => words.sync_why_silent().to_string(),
        Standing::Synced => words.sync_why_synced(&words.ago(moment(device.reported.unwrap_or(now), ctx.now), ctx.now)),
        Standing::Away => {
            let unknown = device.about || device.unpulled > 0 || (!device.synced && device.missing_objects == 0);
            if left > 0 {
                words.sync_away(&since, Some(&size))
            } else if unknown {
                words.sync_away_unknown(&since)
            } else {
                words.sync_away(&since, None)
            }
        }
        Standing::Syncing => {
            if records == 0 && device.behind < CAUGHT_UP && device.unpulled == 0 && device.missing_objects > 0 {
                words.sync_why_files(device.missing_objects, &text::size(device.missing_bytes))
            } else if left > 0 {
                let eta = (records > 0 && device.rate > 0)
                    .then(|| words.sync_eta(&lasted(words, (records as f64 / device.rate as f64 * 1000.0) as i64)));
                words.sync_why_syncing(&size, eta.as_deref())
            } else {
                words.sync_why_behind(&lasted(words, device.behind as i64))
            }
        }
    }
}

/// What the sheet beside the list says of a device.
fn sheet_of(ctx: &Ctx, device: &DeviceSync, read: &Read, status: &SyncStatus, width: usize) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let now = ctx.now.as_millisecond();
    let standing = standing_of(device);
    let mut title = vec![Span::styled(device.machine.to_string(), look.text(Role::Text).add_modifier(Modifier::BOLD))];
    if device.machine == read.local.machine {
        title.push(Span::styled(format!("  {}", words.sync_this_one()), look.text(Role::Faint)));
    }
    let mut rows = vec![Row::new(Line::from(title)), Row::new(quiet(ctx, words.sync_kind(&device.kind))), Row::blank()];
    rows.extend(text::wrap_plain(&why(ctx, device, now), look.text(Role::Text), width).into_iter().map(Row::new));
    let row = |name: &str, value: String| {
        led(
            ctx,
            vec![Span::styled(name.to_string(), look.text(Role::Text))],
            Span::styled(value, look.text(Role::Muted)),
            width,
        )
    };
    let parts: Vec<Row> = device
        .left
        .iter()
        .filter(|(_, bytes)| *bytes > 0)
        .map(|(part, bytes)| row(words.sync_part(*part), text::size(*bytes)))
        .chain((device.missing_bytes > 0).then(|| {
            row(
                words.sync_files_part(),
                words.sync_file_count(device.missing_objects, &text::size(device.missing_bytes)),
            )
        }))
        .collect();
    if !parts.is_empty() {
        rows.push(Row::blank());
        rows.extend(parts);
    }
    let fact = |name: &str, value: String| field(ctx, name, vec![Span::styled(value, look.text(Role::Muted))]);
    let mut facts = Vec::new();
    if device.missing_objects > 0 && device.missing_bytes == 0 {
        facts.push(fact(words.sync_fact_files(), device.missing_objects.to_string()));
    }
    if device.unpulled > 0 {
        let named: Vec<String> = device.unpulled_scopes.iter().take(3).map(|scope| words.sync_scope(scope)).collect();
        let rest = u64::from(device.unpulled).saturating_sub(named.len() as u64);
        let said = if named.is_empty() {
            words.sync_scopes(u64::from(device.unpulled))
        } else if rest > 0 {
            format!("{} {}", named.join("、"), words.sync_more(rest))
        } else {
            named.join("、")
        };
        facts.push(fact(words.sync_fact_unpulled(), said));
    }
    if device.unsent_frames > 0 {
        facts.push(fact(
            words.sync_fact_upload(),
            words.sync_frames(device.unsent_frames, &text::size(device.unsent_bytes)),
        ));
    }
    if device.rate > 0 {
        facts.push(fact(words.sync_fact_rate(), words.sync_per_second(&text::size(device.rate))));
    }
    if let Some(reported) = device.reported {
        if let Some(since) = device.since {
            let name = if device.online { words.sync_fact_online() } else { words.sync_fact_offline() };
            facts.push(fact(name, lasted(words, now - since)));
        }
        if standing != Standing::Synced {
            facts.push(fact(words.sync_fact_reported(), words.ago(moment(reported, ctx.now), ctx.now)));
        }
    }
    if !facts.is_empty() {
        rows.push(Row::blank());
        rows.extend(facts);
    }
    if standing != Standing::Silent {
        rows.push(Row::blank());
        let head = format!("{} · {}", words.sync_line_title(), words.sync_span(read.hours));
        rows.push(Row::new(quiet(ctx, head)));
        let points: Vec<&LagPoint> = status.points.iter().filter(|point| point.machine == device.machine).collect();
        if points.is_empty() {
            rows.push(Row::new(quiet(ctx, words.sync_line_empty())));
        } else {
            let from = status.at - i64::from(read.hours) * 3_600_000;
            rows.push(Row::new(Line::from(strip(ctx, &points, from, status.at, width))));
            rows.extend(
                text::wrap_plain(words.sync_line_said(), look.text(Role::Faint), width).into_iter().map(Row::new),
            );
        }
    }
    rows
}

pub(super) struct SyncPage {
    crumbs: Vec<String>,
    logins: Vec<Who>,
    reads: Vec<Option<Result<Read, String>>>,
    hours: u32,
    list: List,
    /// The devices whose details are shown under them, where no sheet
    /// beside the list says them.
    open: BTreeSet<(usize, String)>,
}

async fn read(world: &World, at: usize, who: &Who, hours: u32) -> Came {
    let call = Call::SyncStatus { hub: who.id.clone(), account: who.account.clone(), hours, machine: None };
    let read = match world.call(call).await {
        Ok((Reply::SyncStatus { local, hub, unreached }, _)) => Ok(Read { hours, local, hub, unreached }),
        Ok((other, _)) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    };
    Came { at, read, hours }
}

impl SyncPage {
    pub(super) fn new(crumbs: Vec<String>) -> Self {
        Self {
            crumbs,
            logins: Vec::new(),
            reads: Vec::new(),
            hours: SPANS[0],
            list: List::default(),
            open: BTreeSet::new(),
        }
    }

    fn asks(&self) -> Vec<Ask> {
        let hours = self.hours;
        self.logins
            .iter()
            .cloned()
            .enumerate()
            .map(|(at, who)| Ask::new(move |world| async move { read(&world, at, &who, hours).await }))
            .collect()
    }

    fn spots(&self) -> Vec<Spot> {
        let mut spots = Vec::new();
        for (login, read) in self.reads.iter().enumerate() {
            let Some(Ok(read)) = read else { continue };
            let Some(status) = &read.hub else { continue };
            spots.extend(
                listed(status, read.local.machine.as_str())
                    .into_iter()
                    .map(|(_, device)| Spot { login, machine: device.machine.to_string() }),
            );
        }
        spots
    }

    /// One login's part of the page.
    fn login_rows(&self, ctx: &Ctx, login: usize, width: usize, spots: &[Spot], inline: bool, rows: &mut Vec<Row>) {
        let look = &ctx.look;
        let words = &ctx.words;
        let now = ctx.now.as_millisecond();
        let read = match self.reads.get(login) {
            Some(Some(Ok(read))) => read,
            Some(Some(Err(why))) => {
                rows.push(Row::new(wrong(ctx, words.sync_failed())));
                rows.push(Row::new(quiet(ctx, text::first_line(why))));
                return;
            }
            _ => {
                rows.push(Row::new(quiet(ctx, words.sync_reading())));
                return;
            }
        };
        let here = &read.local;
        let status = read.hub.as_deref();
        let mine = status.and_then(|status| status.devices.iter().find(|device| device.machine == here.machine));
        let cut = here.cut_off.is_some() || status.is_none();
        let value = |said: String, role: Role| Span::styled(said, look.text(role));
        let row = |name: &str, said: Span<'static>| {
            led(ctx, vec![Span::styled(name.to_string(), look.text(Role::Text))], said, width)
        };
        paint::open_section(rows, paint::section(words.sync_here_title(), look));
        let up = match (&here.unread, here.unsent_frames) {
            (Some(_), _) => value(words.sync_failed().to_string(), Role::Wrong),
            (None, 0) => value(words.sync_nothing_unsent().to_string(), Role::Muted),
            (None, frames) => value(words.sync_to_upload(frames, &text::size(here.unsent_bytes)), Role::Caution),
        };
        rows.push(row(words.sync_up(), up));
        let down = match mine {
            _ if cut => value(words.sync_resumes().to_string(), Role::Faint),
            Some(mine) if mine.reported.is_some() && mine.synced => value(words.sync_synced().to_string(), Role::Muted),
            Some(mine) if mine.reported.is_some() => {
                let records = records(mine);
                if to_take(mine) > 0 {
                    let mut said = words.sync_catching(&left_said(mine));
                    if records > 0 && mine.rate > 0 {
                        let eta = lasted(words, (records as f64 / mine.rate as f64 * 1000.0) as i64);
                        said = format!("{said}  {}", words.sync_eta(&eta));
                    }
                    value(said, Role::Caution)
                } else {
                    value(words.sync_behind_by(&lasted(words, mine.behind as i64)), Role::Caution)
                }
            }
            _ => value(words.sync_never_reported().to_string(), Role::Faint),
        };
        rows.push(row(words.sync_down(), down));
        if cut {
            let said = match here.cut_off {
                Some(since) => words.sync_cut_off(&lasted(words, now - since)),
                None => words.sync_unreached().to_string(),
            };
            rows.extend(text::wrap_plain(&said, look.text(Role::Caution), width).into_iter().map(Row::new));
            // The link's own word for why, and why the hub's part is missing.
            let unreached = read.unreached.as_ref().filter(|_| status.is_none());
            for why in here.why.iter().chain(unreached.filter(|why| Some(*why) != here.why.as_ref())) {
                rows.extend(text::wrap_plain(why, look.text(Role::Faint), width).into_iter().map(Row::new));
            }
        }
        let Some(status) = status else { return };
        paint::open_section(rows, paint::section(words.sync_hub_title(), look));
        let totals = &status.totals;
        for held in [
            words.sync_conversations(totals.conversations),
            words.sync_hub_files(totals.files, &text::size(totals.file_bytes)),
            words.sync_records(&text::size(totals.record_bytes)),
        ] {
            rows.push(Row::new(Line::from(Span::styled(held, look.text(Role::Text)))));
        }
        rows.extend(text::wrap_plain(words.sync_hub_said(), look.text(Role::Faint), width).into_iter().map(Row::new));
        let synced = status.devices.iter().filter(|device| standing_of(device) == Standing::Synced).count();
        let summary = match status.devices.len() {
            0 => String::new(),
            all if synced == all => words.sync_all(all),
            all => words.sync_some(synced, all),
        };
        let head =
            paint::section(words.sync_devices(), look).right(Line::from(Span::styled(summary, look.text(Role::Muted))));
        paint::open_section(rows, head);
        if status.devices.is_empty() {
            rows.push(Row::new(quiet(ctx, words.sync_none_reported())));
            return;
        }
        let names = status
            .devices
            .iter()
            .map(|device| {
                text::width(device.machine.as_str())
                    + if device.machine == here.machine { text::width(words.sync_this_one()) + 2 } else { 0 }
            })
            .max()
            .unwrap_or(0);
        let columns = Columns::of(width, names);
        let from = status.at - i64::from(read.hours) * 3_600_000;
        let mut last = None;
        for (standing, device) in listed(status, here.machine.as_str()) {
            if last != Some(standing) {
                last = Some(standing);
                let count = status.devices.iter().filter(|one| standing_of(one) == standing).count();
                let index = ORDER.iter().position(|one| *one == standing).unwrap_or(0);
                let (first, second) = match standing {
                    Standing::Syncing => (words.sync_head_left(), words.sync_head_behind()),
                    Standing::Away => (words.sync_head_away(), words.sync_head_on_return()),
                    _ => ("", ""),
                };
                if rows.last().is_some_and(|row: &Row| row.item.is_some()) {
                    rows.push(Row::blank());
                }
                let name = format!("{}  {count}", words.sync_standing(index));
                let left = Line::from(vec![
                    Span::styled(padded(&name, columns.name), look.text(Role::Muted)),
                    Span::styled(padded(first, columns.first), look.text(Role::Faint)),
                    Span::styled(padded(second, columns.second), look.text(Role::Faint)),
                ]);
                let right = if columns.cells > 0 && standing != Standing::Silent {
                    Line::from(Span::styled(words.sync_head_recent(read.hours), look.text(Role::Faint)))
                } else {
                    Line::default()
                };
                rows.push(Row::new(left).right(right));
                if standing == Standing::Silent {
                    rows.extend(
                        text::wrap_plain(words.sync_silent_said(), look.text(Role::Faint), width)
                            .into_iter()
                            .map(Row::new),
                    );
                }
            }
            let spot = Spot { login, machine: device.machine.to_string() };
            let Some(item) = spots.iter().position(|one| *one == spot) else { continue };
            let (first, second) = figures(ctx, device, standing, now);
            let mut name = vec![Span::styled(device.machine.to_string(), look.text(Role::Text))];
            let mut used = text::width(device.machine.as_str());
            if device.machine == here.machine {
                let tag = format!("  {}", words.sync_this_one());
                used += text::width(&tag);
                name.push(Span::styled(tag, look.text(Role::Faint)));
            }
            name.push(Span::raw(" ".repeat(columns.name.saturating_sub(used))));
            name.push(Span::styled(padded(&first, columns.first), look.text(Role::Muted)));
            name.push(Span::styled(padded(&second, columns.second), look.text(Role::Muted)));
            let right = if columns.cells > 0 && standing != Standing::Silent {
                let points: Vec<&LagPoint> =
                    status.points.iter().filter(|point| point.machine == device.machine).collect();
                Line::from(strip(ctx, &points, from, status.at, columns.cells))
            } else {
                Line::default()
            };
            rows.push(Row::new(Line::from(name)).right(right).item(item));
            if inline && self.open.contains(&(login, device.machine.to_string())) {
                for detail in sheet_of(ctx, device, read, status, width.saturating_sub(4)).into_iter().skip(3) {
                    let mut line = detail.left;
                    line.spans.insert(0, Span::raw("    "));
                    rows.push(Row { left: line, ..detail });
                }
            }
        }
    }
}

impl View for SyncPage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.logins = super::accounts(ctx);
        self.reads = self.logins.iter().map(|_| None).collect();
        self.asks()
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || self.logins.is_empty() {
            return Vec::new();
        }
        let (logins, hours) = (self.logins.clone(), self.hours);
        vec![Sub::new(format!("sync:{hours}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(AGAIN).await;
                for (at, who) in logins.iter().enumerate() {
                    if !tell.tell(read(&world, at, who, hours).await) {
                        return;
                    }
                }
            }
        })]
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        // An answer for a span no longer chosen is let go.
        if came.hours == self.hours
            && let Some(read) = self.reads.get_mut(came.at)
        {
            *read = Some(came.read);
        }
        Act::Stay
    }

    fn key(&mut self, _ctx: &Ctx, key: KeyEvent) -> Act {
        let spots = self.spots();
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char('[') | KeyCode::Char(']') => {
                let at = SPANS.iter().position(|hours| *hours == self.hours).unwrap_or(0);
                let next =
                    if key.code == KeyCode::Char(']') { (at + 1).min(SPANS.len() - 1) } else { at.saturating_sub(1) };
                if SPANS[next] == self.hours {
                    return Act::Stay;
                }
                self.hours = SPANS[next];
                Act::All(self.asks().into_iter().map(Act::Ask).collect())
            }
            KeyCode::Enter => {
                if let Some(spot) = spots.get(self.list.selected) {
                    let key = (spot.login, spot.machine.clone());
                    if !self.open.remove(&key) {
                        self.open.insert(key);
                    }
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = crate::pages::width_beside(area);
        let room = crate::pages::sheet_width(area);
        let spots = self.spots();
        self.list.clamp(spots.len());
        let mut rows = Vec::new();
        if self.logins.is_empty() {
            rows.push(Row::new(quiet(ctx, words.sync_none_reported())));
        }
        let many = self.logins.len() > 1;
        for (login, who) in self.logins.iter().enumerate() {
            if many {
                if !rows.is_empty() {
                    rows.push(Row::blank());
                }
                let named = format!("{}  ·  {}", who.account, who.hub);
                rows.push(Row::new(Line::from(crate::pages::title(ctx, named))));
            }
            self.login_rows(ctx, login, width, &spots, room.is_none(), &mut rows);
        }
        let spot = spots.get(self.list.selected);
        let beside = match (spot, room) {
            (Some(spot), Some(room)) => match self.reads.get(spot.login) {
                Some(Some(Ok(read))) => read
                    .hub
                    .as_deref()
                    .and_then(|status| {
                        let device = status.devices.iter().find(|device| device.machine.as_str() == spot.machine)?;
                        Some(sheet_of(ctx, device, read, status, room))
                    })
                    .unwrap_or_default(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let mut keys: Vec<(&str, &str)> = vec![("[ ]", words.sync_key_span())];
        if room.is_none() && spot.is_some() {
            keys.push(("Enter", words.data_key_open()));
        }
        keys.push(("Esc", words.kit_back()));
        let mut crumbs = self.crumbs.clone();
        crumbs.push(words.here_sync().to_string());
        let spans: Vec<Span<'static>> = SPANS
            .iter()
            .enumerate()
            .flat_map(|(at, hours)| {
                let role = if *hours == self.hours { Role::Text } else { Role::Faint };
                let gap = if at > 0 { "  " } else { "" };
                [Span::raw(gap), Span::styled(words.sync_span(*hours).to_string(), look.text(role))]
            })
            .collect();
        let page = Sheet { place: None, crumbs, right: Line::from(spans), rows, keys, note: None };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
    }
}
