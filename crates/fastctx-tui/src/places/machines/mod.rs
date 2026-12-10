//! The machines place: every machine the accounts here work on, this
//! computer and their own first, each group after, those shared and those
//! assisting last. A section of many machines is a grid, a dot a machine;
//! the arrows walk it. Beside the list, a sheet says how the machine the
//! keys are on stands, its processor, memory and disk read from it while
//! it is chosen.

mod log;
mod machine;
mod manage;
mod roster;
mod troubles;
mod updates;
mod updates_acts;
mod words;
mod words_manage;
mod words_updates;
mod words_watch;

use std::collections::HashMap;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::accounts::{AccountChange, group_name};
use fastctx_types::stats::MachineStats;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use self::log::LogPage;
use self::machine::MachinePage;
use self::roster::{Hold, Roster, Seat};
use self::troubles::TroublesPage;
use self::updates::UpdatesPage;
use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::find;
use crate::kit::narrow::Narrow;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::reach;
use crate::text;
use crate::view::{Ask, Got, Offer, Sub, View};
use crate::words::Words;

/// The page of the machine `name` of the network `hub`, under `crumbs`,
/// where the accounts here reach it.
pub(crate) fn machine_page(
    ctx: &Ctx,
    name: &fastctx_types::MachineName,
    hub: &fastctx_types::access::HubId,
    crumbs: Vec<String>,
) -> Option<Page> {
    let world = ctx.world.as_ref()?;
    let roster = Roster::of(world, ctx.words.machines_mine(), ctx.words.machines_assisting());
    let seat = roster.seats.into_iter().find(|seat| seat.name == *name && seat.hub_id == *hub)?;
    Some(Page::View(Box::new(MachinePage::new(crumbs, seat))))
}

/// The dot of a machine away.
const AWAY: &str = "◦";
/// How long a machine is chosen before it is read: walking past it reads
/// nothing.
const SETTLE: Duration = Duration::from_millis(400);
/// How often the machine chosen is read again.
const AGAIN: Duration = Duration::from_secs(15);
/// The most cells a grid's line has.
const CELLS: usize = 16;

/// What was read of a machine.
enum Read {
    Got(Box<MachineStats>),
    Failed(String),
}

/// What came: what a machine said of itself, by how it is written.
struct Came(String, Result<Box<MachineStats>, String>);

/// The roster, and the sections shown of it with the machines of each.
type Listing = (Roster, Vec<(usize, Vec<usize>)>);

/// A group changed: what to say of it, or why it was not.
struct Grouped(Result<String, String>);

/// What rises over the list.
enum Over {
    Menu(Menu<String>),
    /// A new name for the group of the machine chosen.
    Rename(Seat, Form),
    /// Ending the group of the machine chosen.
    End(Seat, Confirm),
}

#[derive(Default)]
pub struct MachinesPage {
    narrow: Narrow,
    /// The machine the keys are on, by its place in the order drawn.
    at: usize,
    list: List,
    /// How many cells each section's grid had a line as last drawn.
    columns: Vec<usize>,
    read: HashMap<String, Read>,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

/// The dot a machine is drawn with, and its colour: working, online, wanting
/// a look, away.
fn dot(seat: &Seat) -> (&'static str, Role) {
    if !seat.online {
        (AWAY, Role::Faint)
    } else if seat.troubled() {
        (crate::transcript::DOT, Role::Accent)
    } else if seat.working > 0 {
        (crate::transcript::DOT, Role::Alive)
    } else {
        (crate::transcript::DOT, Role::Text)
    }
}

/// What is said beside a machine on its line.
fn state(words: &Words, seat: &Seat, now: jiff::Timestamp) -> (String, Role) {
    if seat.here {
        return (words.machines_here().into(), Role::Faint);
    }
    if !seat.online {
        let said = match seat.since {
            Some(since) => words.machines_away(&words.since(since, now)),
            None => words.machines_away_plain().into(),
        };
        return (said, Role::Faint);
    }
    match seat.strain {
        Some(fastctx_types::health::Strain::Stuck) => return (words.machines_stuck().into(), Role::Accent),
        Some(fastctx_types::health::Strain::Busy) => return (words.machines_busy().into(), Role::Caution),
        None => {}
    }
    if seat.hub_machine {
        return (words.machines_hub().into(), Role::Faint);
    }
    if seat.working > 0 {
        return (words.machines_working(seat.working), Role::Muted);
    }
    (String::new(), Role::Faint)
}

impl MachinesPage {
    pub fn new() -> Self {
        Self::default()
    }

    /// The roster, and of it the sections shown and their machines, as what
    /// is typed to narrow by leaves them.
    fn listing(&self, ctx: &Ctx) -> Option<Listing> {
        let world = ctx.world.as_ref()?;
        let words = &ctx.words;
        let roster = Roster::of(world, words.machines_mine(), words.machines_assisting());
        let query = self.narrow.query();
        let shown = roster
            .sections
            .iter()
            .enumerate()
            .map(|(at, section)| {
                let seats = section
                    .seats
                    .iter()
                    .copied()
                    .filter(|seat| {
                        query.is_empty() || find::score(query, &roster.seats[*seat].written.to_string()).is_some()
                    })
                    .collect::<Vec<_>>();
                (at, seats)
            })
            .filter(|(_, seats)| !seats.is_empty())
            .collect();
        Some((roster, shown))
    }

    /// The machine the keys are on.
    fn under(&self, ctx: &Ctx) -> Option<Seat> {
        let (roster, shown) = self.listing(ctx)?;
        let seat = shown.iter().flat_map(|(_, seats)| seats.iter()).nth(self.at)?;
        roster.seats.get(*seat).cloned()
    }

    /// The account here that may rename or end `seat`'s group: its holder,
    /// or its network's super administrator.
    fn grouper(ctx: &Ctx, seat: &Seat) -> Option<fastctx_types::access::HubAccount> {
        let world = ctx.world.as_ref()?;
        let hub = world.accounts.hubs.iter().find(|hub| hub.hub == seat.hub_id)?;
        if !hub.groups || seat.group.is_none() {
            return None;
        }
        reach::holder(world, &seat.name).or_else(|| {
            reach::logins(world).into_iter().find(|login| login.hub == seat.hub_id && reach::is_super(world, login))
        })
    }

    /// What can be done from the list, beyond a machine's own page: its
    /// alerts, the record of changes, the networks' updates, and the group
    /// of the machine chosen.
    fn offers(&self, ctx: &Ctx) -> Vec<Offer> {
        let words = &ctx.words;
        let mut offers = Vec::new();
        if troubles::told_at_all(ctx) {
            let open = troubles::open(ctx);
            let about = if open > 0 { words.troubles_count(open) } else { String::new() };
            offers.push(Offer::new("troubles", words.troubles_title()).about(about));
        }
        if let Some(world) = &ctx.world {
            let hubs: Vec<_> = world.accounts.hubs.iter().filter(|hub| !hub.logins.is_empty()).collect();
            for (at, hub) in hubs.iter().enumerate() {
                let name = if hubs.len() > 1 {
                    words.updates_of(hub.name.as_str())
                } else {
                    words.updates_title().to_string()
                };
                offers.push(Offer::new(format!("updates:{at}"), name));
            }
            if !hubs.is_empty() {
                offers.push(Offer::new("log", words.log_title()));
            }
        }
        if let Some(seat) = self.under(ctx)
            && let (Some(group), Some(_)) = (&seat.group, Self::grouper(ctx, &seat))
        {
            offers.push(Offer::new("group-rename", words.machines_group_rename(group)));
            offers.push(Offer::new("group-end", words.machines_group_end(group)));
        }
        offers
    }

    /// Does what `id` names among the offers.
    fn take(&mut self, ctx: &Ctx, id: &str) -> Act {
        let words = &ctx.words;
        match id {
            "troubles" => Act::Push(Page::View(Box::new(TroublesPage::new()))),
            "log" => Act::Push(Page::View(Box::new(LogPage::new(ctx)))),
            updates if updates.starts_with("updates:") => {
                let Some(world) = &ctx.world else { return Act::Stay };
                let at: usize = updates["updates:".len()..].parse().unwrap_or(0);
                let hub = world.accounts.hubs.iter().filter(|hub| !hub.logins.is_empty()).nth(at);
                // The view is read as the network's super administrator where
                // this computer is logged in as one, so its policy shows.
                let login = hub.and_then(|hub| {
                    let by = |account: &&fastctx_types::AccountName| {
                        hub.accounts
                            .iter()
                            .any(|seen| seen.name == **account && seen.level == fastctx_types::accounts::Level::Super)
                    };
                    hub.logins.iter().find(by).or(hub.logins.first()).map(|account| (hub.name.clone(), account.clone()))
                });
                match login {
                    Some((hub, account)) => Act::Push(Page::View(Box::new(UpdatesPage::new(hub, account)))),
                    None => Act::Stay,
                }
            }
            "group-rename" | "group-end" => {
                let Some(seat) = self.under(ctx) else { return Act::Stay };
                let Some(group) = seat.group.clone() else { return Act::Stay };
                if id == "group-rename" {
                    let field = Field::text("group", words.machine_group_name(), &group)
                        .hint(words.machine_group_rule())
                        .needed();
                    let form = Form::new(words.machines_group_rename(&group), words.kit_save(), vec![field]);
                    self.over = Some(Over::Rename(seat, form));
                } else {
                    let confirm = Confirm::new(
                        words.machines_group_end(&group),
                        words.machines_group_end_what(),
                        words.machines_group_end_go(),
                    );
                    self.over = Some(Over::End(seat, confirm));
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    /// Renames `seat`'s group to `to`, or ends it with none.
    fn regroup(ctx: &Ctx, seat: &Seat, to: Option<String>) -> Act {
        let words = &ctx.words;
        let (Some(by), Some(owner), Some(from)) = (Self::grouper(ctx, seat), seat.owner.clone(), seat.group.clone())
        else {
            return Act::Stay;
        };
        let said = match &to {
            Some(to) => words.machines_group_renamed(&from, to),
            None => words.machines_group_ended(&from),
        };
        let hub = seat.hub.clone();
        Act::Ask(Ask::new(move |world| async move {
            let change = AccountChange::RenameGroup { owner, from, to };
            Grouped(world.account(Some(hub), by.account, change).await.map(|_| said).map_err(|error| error.to_string()))
        }))
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Menu(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(id) => {
                    self.over = None;
                    self.take(ctx, &id)
                }
            },
            Over::Rename(seat, form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => match group_name(&form.raw("group")) {
                    Ok(Some(to)) => {
                        form.working(ctx);
                        let seat = seat.clone();
                        Self::regroup(ctx, &seat, Some(to))
                    }
                    _ => {
                        form.wrong("group", words.machine_group_rule());
                        Act::Stay
                    }
                },
            },
            Over::End(seat, confirm) => match confirm.key(key) {
                Answer::Nothing => Act::Stay,
                Answer::Left => {
                    self.over = None;
                    Act::Stay
                }
                Answer::Go => {
                    confirm.working();
                    let seat = seat.clone();
                    Self::regroup(ctx, &seat, None)
                }
            },
        }
    }

    /// Moves the keys for an arrow: across a grid's cells and lines, along
    /// the lines elsewhere.
    fn walk(&mut self, ctx: &Ctx, code: KeyCode) {
        let Some((roster, shown)) = self.listing(ctx) else { return };
        let total: usize = shown.iter().map(|(_, seats)| seats.len()).sum();
        if total == 0 {
            return;
        }
        let mut before = 0;
        let mut place = None;
        for (index, (section, seats)) in shown.iter().enumerate() {
            if self.at < before + seats.len() {
                place = Some((index, *section, self.at - before, seats.len(), before));
                break;
            }
            before += seats.len();
        }
        let Some((_, section, within, len, start)) = place else {
            self.at = total - 1;
            return;
        };
        let grid = roster.sections[section].grid;
        let columns = self.columns.get(section).copied().filter(|columns| *columns > 0).unwrap_or(CELLS);
        let last = total - 1;
        self.at = match (code, grid) {
            (KeyCode::Up | KeyCode::Char('k'), true) if within >= columns => self.at - columns,
            (KeyCode::Down | KeyCode::Char('j'), true) if within + columns < len => self.at + columns,
            // From a grid's last line on to what follows it.
            (KeyCode::Down | KeyCode::Char('j'), true) if within / columns < (len - 1) / columns => start + len - 1,
            (KeyCode::Down | KeyCode::Char('j'), true) => (start + len).min(last),
            (KeyCode::Left | KeyCode::Char('h'), true) => self.at.saturating_sub(1),
            (KeyCode::Right | KeyCode::Char('l'), true) => (self.at + 1).min(last),
            (KeyCode::Up | KeyCode::Char('k'), _) => self.at.saturating_sub(1),
            (KeyCode::Down | KeyCode::Char('j'), _) => (self.at + 1).min(last),
            (KeyCode::PageUp, _) => self.at.saturating_sub(10),
            (KeyCode::PageDown, _) => (self.at + 10).min(last),
            (KeyCode::Home, _) => 0,
            (KeyCode::End, _) => last,
            _ => self.at,
        };
    }

    /// What is said of `seat` on the sheet beside the list.
    fn about(&self, ctx: &Ctx, seat: &Seat, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let world = ctx.world.as_ref();
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows = Vec::new();
        let system = seat.facts.as_ref().map(|facts| format!("{} {}", facts.os, facts.arch)).unwrap_or_default();
        rows.push(
            Row::new(Line::from(title(ctx, seat.written.to_string())))
                .right(Line::from(Span::styled(system, look.text(Role::Faint)))),
        );
        let standing = if seat.online {
            words.machines_connected(seat.here, seat.since.map(|since| words.since(since, ctx.now)).as_deref())
        } else {
            seat.since.map_or_else(
                || words.machines_away_plain().to_string(),
                |since| words.machines_away(&words.since(since, ctx.now)),
            )
        };
        rows.push(Row::new(quiet(ctx, standing)));
        rows.push(Row::blank());
        let cells = width.saturating_sub(11 + 22).clamp(6, 20);
        if seat.online {
            match self.read.get(&seat.written.to_string()) {
                None => rows.push(Row::new(quiet(ctx, words.machines_reading()))),
                Some(Read::Failed(why)) => {
                    rows.push(Row::new(quiet(ctx, words.machines_unread(&text::first_line(why)))))
                }
                Some(Read::Got(stats)) => {
                    if let Some(busy) = stats.cpu.busy {
                        let mut spans = bar(ctx, f64::from(busy), cells);
                        spans.push(Span::styled(format!("  {:.0}%", busy * 100.0), look.text(Role::Text)));
                        rows.push(field(ctx, words.machines_cpu(), spans));
                    }
                    let memory = &stats.memory;
                    if memory.total > 0 {
                        let mut spans = bar(ctx, memory.used as f64 / memory.total as f64, cells);
                        let said = format!("  {} / {}", text::size(memory.used), text::size(memory.total));
                        spans.push(Span::styled(said, look.text(Role::Text)));
                        rows.push(field(ctx, words.machines_memory(), spans));
                    }
                    // The disk nearest to full.
                    let disk = stats.disks.iter().filter(|disk| disk.total > 1 << 30).min_by(|a, b| {
                        let left = |disk: &&fastctx_types::stats::Disk| disk.free as f64 / disk.total as f64;
                        left(a).total_cmp(&left(b))
                    });
                    if let Some(disk) = disk {
                        let used = 1.0 - disk.free as f64 / disk.total as f64;
                        let mut spans = bar(ctx, used, cells);
                        let said = words.machines_disk_free(&disk.at, &text::size(disk.free));
                        let role = if used >= 0.9 { Role::Caution } else { Role::Text };
                        spans.push(Span::styled(format!("  {said}"), look.text(role)));
                        rows.push(field(ctx, words.machines_disk(), spans));
                    }
                }
            }
            rows.push(Row::blank());
        }
        if let Some(facts) = &seat.facts {
            rows.push(field(ctx, words.machines_version(), plain(facts.version.clone())));
        }
        if seat.hold != Hold::Mine
            && let Some(owner) = &seat.owner
        {
            rows.push(field(ctx, words.machines_owner(), plain(owner.to_string())));
        }
        if let Some(group) = &seat.group {
            rows.push(field(ctx, words.machines_group(), plain(group.clone())));
        }
        let hub = world.and_then(|world| world.accounts.hubs.iter().find(|hub| hub.hub == seat.hub_id));
        if let Some(hub) = hub {
            let shared: Vec<String> = hub
                .shares
                .iter()
                .filter(|share| share.machine == seat.name)
                .map(|share| match share.jobs {
                    Some(jobs) => format!("{}（{}）", share.account, words.machines_jobs_most(jobs)),
                    None => share.account.to_string(),
                })
                .collect();
            if !shared.is_empty() {
                rows.push(field(ctx, words.machines_shared(), plain(shared.join(words.listed()))));
            }
            for assist in hub.assists.iter().filter(|assist| assist.machine == seat.name) {
                let mut said = format!("{} · {}", assist.account, words.agent(assist.agent.as_str()));
                if let Some(until) = assist.until {
                    said = format!("{said} · {}", crate::words::clock(until, ctx.now));
                }
                rows.push(field(ctx, words.machines_assisted(), plain(said)));
            }
        }
        if seat.working > 0 {
            rows.push(field(ctx, words.machines_at_work(), plain(seat.working.to_string())));
        }
        if seat.managed {
            rows.push(Row::blank());
            rows.push(Row::new(quiet(ctx, words.machines_managed())));
        }
        rows
    }
}

impl View for MachinesPage {
    /// The machine chosen is read a moment after it is chosen, and again
    /// while it stays chosen.
    fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        let Some(seat) = self.under(ctx).filter(|seat| top && seat.online) else { return Vec::new() };
        if seat.facts.as_ref().is_some_and(|facts| !facts.stats) {
            return Vec::new();
        }
        let key = seat.written.to_string();
        let machine = (!seat.here).then(|| seat.written.clone());
        vec![Sub::new(format!("machine-stats:{key}"), move |world, tell| async move {
            tokio::time::sleep(SETTLE).await;
            loop {
                let read = world.stats(machine.clone(), None, None).await;
                if !tell.tell(Came(key.clone(), read.map(Box::new).map_err(|error| error.to_string()))) {
                    return;
                }
                tokio::time::sleep(AGAIN).await;
            }
        })]
    }

    fn typing(&self) -> bool {
        self.narrow.typing() || matches!(self.over, Some(Over::Rename(..)))
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Rename(_, form)) => form.paste(&pasted),
            _ => {
                self.narrow.paste(&pasted);
            }
        }
        Act::Stay
    }

    fn menu(&self, ctx: &Ctx) -> Vec<Offer> {
        self.offers(ctx)
    }

    fn chosen(&mut self, ctx: &Ctx, id: &str) -> Act {
        self.take(ctx, id)
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let got = match got.downcast::<Grouped>() {
            Ok(grouped) => {
                match grouped.0 {
                    Ok(said) => {
                        self.over = None;
                        self.said = Some((said, false));
                    }
                    Err(why) => match &mut self.over {
                        Some(Over::Rename(_, form)) => form.failed(why),
                        Some(Over::End(_, confirm)) => confirm.failed(why),
                        _ => self.said = Some((why, true)),
                    },
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        let Came(key, read) = *came;
        let read = match read {
            Ok(stats) => Read::Got(stats),
            Err(why) => Read::Failed(why),
        };
        self.read.insert(key, read);
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        if self.narrow.key(&key) {
            self.at = 0;
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Char('.') => {
                let items: Vec<Item<String>> = self
                    .offers(ctx)
                    .into_iter()
                    .map(|offer| {
                        let item = Item::new(offer.name, offer.id);
                        if offer.about.is_empty() { item } else { item.about(offer.about) }
                    })
                    .collect();
                if !items.is_empty() {
                    self.over = Some(Over::Menu(Menu::new(ctx.words.machines(), items)));
                }
                Act::Stay
            }
            KeyCode::Enter => match self.under(ctx) {
                Some(seat) => {
                    let crumbs = vec![ctx.words.machines().to_string()];
                    Act::Push(Page::View(Box::new(MachinePage::new(crumbs, seat))))
                }
                None => Act::Stay,
            },
            KeyCode::Char('q') => Act::Quit,
            code => {
                self.walk(ctx, code);
                Act::Stay
            }
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = crate::pages::width_beside(area);
        let mut rows = self.narrow.rows(ctx);
        let mut item = 0;
        let mut selected = 0;
        // The grid's line the keys are on, and the cell in it.
        let mut cell: Option<(usize, usize)> = None;
        let mut chosen = None;
        let shown = self.listing(ctx);
        self.columns.clear();
        match &shown {
            None => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            Some((roster, sections)) if sections.is_empty() && !self.narrow.is_on() => {
                let _ = roster;
                rows.push(Row::new(quiet(ctx, words.machines_none())));
            }
            Some((_, sections)) if sections.is_empty() => rows.push(Row::new(quiet(ctx, words.kit_none_found()))),
            Some(_) => {}
        }
        let total: usize =
            shown.as_ref().map_or(0, |(_, sections)| sections.iter().map(|(_, seats)| seats.len()).sum());
        self.at = self.at.min(total.saturating_sub(1));
        let mut grids = false;
        if let Some((roster, sections)) = &shown {
            self.columns = vec![0; roster.sections.len()];
            let mut before = 0;
            for (section, seats) in sections {
                let grid = roster.sections[*section].grid;
                let title = &roster.sections[*section].title;
                let mut head = paint::section(title, look);
                if grid {
                    let online = seats.iter().filter(|seat| roster.seats[**seat].online).count();
                    let count = words.machines_online_of(online, seats.len());
                    head = head.right(Line::from(Span::styled(count, look.text(Role::Faint))));
                }
                paint::open_section(&mut rows, head);
                if grid {
                    grids = true;
                    let columns = (width.saturating_sub(10) / 2).clamp(4, CELLS);
                    self.columns[*section] = columns;
                    for (line, chunk) in seats.chunks(columns).enumerate() {
                        let mut spans = Vec::new();
                        for seat in chunk {
                            let (mark, role) = dot(&roster.seats[*seat]);
                            spans.push(Span::styled(format!("{mark} "), look.text(role)));
                        }
                        let first = before + line * columns;
                        if (first..first + chunk.len()).contains(&self.at) {
                            selected = item;
                            cell = Some((rows.len(), self.at - first));
                            chosen = Some(chunk[self.at - first]);
                        }
                        rows.push(Row::new(Line::from(spans)).item(item));
                        item += 1;
                    }
                } else {
                    for (offset, seat) in seats.iter().enumerate() {
                        let one = &roster.seats[*seat];
                        let (mark, role) = dot(one);
                        let name = look.text(if one.online { Role::Text } else { Role::Faint });
                        let left = Line::from(vec![
                            Span::styled(mark, look.text(role)),
                            Span::raw(" "),
                            Span::styled(one.written.to_string(), name),
                        ]);
                        let (said, said_role) = state(words, one, ctx.now);
                        if before + offset == self.at {
                            selected = item;
                            chosen = Some(*seat);
                        }
                        rows.push(
                            Row::new(left).right(Line::from(Span::styled(said, look.text(said_role)))).item(item),
                        );
                        item += 1;
                    }
                }
                before += seats.len();
            }
            if grids {
                let names = words.machines_legend();
                let marks = [
                    (crate::transcript::DOT, Role::Alive),
                    (crate::transcript::DOT, Role::Text),
                    (crate::transcript::DOT, Role::Accent),
                    (AWAY, Role::Faint),
                ];
                let mut spans = Vec::new();
                for ((mark, role), name) in marks.iter().zip(names) {
                    spans.push(Span::styled(format!("{mark} "), look.text(*role)));
                    spans.push(Span::styled(format!("{name}    "), look.text(Role::Faint)));
                }
                rows.push(Row::blank());
                rows.push(Row::new(Line::from(spans)));
            }
        }
        self.list.selected = selected;
        let seat = chosen.and_then(|seat| shown.as_ref().map(|(roster, _)| roster.seats[seat].clone()));
        let beside = match (&seat, crate::pages::sheet_width(area)) {
            (Some(seat), Some(width)) => self.about(ctx, seat, width),
            _ => Vec::new(),
        };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            if seat.is_some() {
                keys.push(("Enter", words.machines_key_details()));
            }
            keys.push(("←↑↓→", words.machines_key_walk()));
            keys.push(("/", words.key_narrow()));
            keys.push((".", words.machines_key_more()));
            keys.push(("Tab", words.key_places()));
            keys.push(("q", words.key_quit()));
        }
        let mut right = Vec::new();
        let open = troubles::open(ctx);
        if open > 0 {
            right.push(Span::styled(words.troubles_count(open), look.text(Role::Caution)));
            right.push(Span::styled("   ", look.text(Role::Faint)));
        }
        if total > 0 {
            right.push(Span::styled(format!("{} / {total}", self.at + 1), look.text(Role::Faint)));
        }
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page =
            Sheet { place: Some(Place::Machines), crumbs: Vec::new(), right: Line::from(right), rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        // In a grid only the cell the keys are on keeps the chosen ground.
        if let Some((_, at)) = cell {
            let body = paint::frame_beside(area).0.body;
            unband(frame.buffer_mut(), body, &ctx.look, body.x + 2 * at as u16);
        }
        self.narrow.caret(ctx, frame, area);
        match &mut self.over {
            Some(Over::Menu(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Rename(_, form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::End(_, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}

/// Gives the chosen line of a grid back its ground but for the cell at
/// `x`: the line's ground told which line it was.
fn unband(buffer: &mut ratatui::buffer::Buffer, body: Rect, look: &crate::design::Look, x: u16) {
    let Some(chosen) = look.cursor(Role::Text).bg else { return };
    let ground = look.ground().bg;
    for y in body.top()..body.bottom() {
        if buffer[(body.x, y)].bg != chosen {
            continue;
        }
        let from = body.x.saturating_sub(2);
        for column in from..(body.right() + 1).min(buffer.area.right()) {
            if column + 1 < x || column > x + 1 {
                if let Some(ground) = ground {
                    buffer[(column, y)].set_bg(ground);
                } else {
                    buffer[(column, y)].set_bg(ratatui::style::Color::Reset);
                }
            }
        }
        return;
    }
}
