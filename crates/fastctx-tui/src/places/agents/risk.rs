//! The pauses of a login: an account's use of it, or the machine's own,
//! held until a holder of the machine lets it go. A holder pauses a use by
//! hand and lets a pause go; says whether a Claude login pauses an account
//! by itself when Claude's safety classifier stops a conversation; and reads
//! what such a stop left: when, whose use, and the conversations sealed,
//! each read as far as its archive holds.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::HubAccount;
use fastctx_types::risk::{ArchiveRead, Cause, PauseAsk, PauseEvent, PauseState, SealedOn, Subject};
use fastctx_types::{AccountName, ResidentId};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Key;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::places::events::Events;
use crate::reach;
use crate::text;
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;

enum Came {
    /// The pauses as they stand after something was asked.
    Pauses(Result<Vec<PauseState>, String>),
    Events(Result<Vec<PauseEvent>, String>),
}

enum Over {
    /// Whose use is paused.
    Whose(Menu<Subject>),
    /// A pause is set, or let go, after being asked.
    Sure(Confirm, PauseAsk),
    /// The login no longer pauses by itself, after being asked.
    Auto(Confirm),
}

/// The thing the keys are on.
#[derive(Clone, Copy)]
enum Under {
    Auto,
    /// One of the pauses that hold, by its place among them.
    Pause(usize),
    /// A conversation sealed: the event, and its place in it.
    Sealed(usize, usize),
}

/// Whose use a pause is of, as the pages name it: the account, marked where
/// it is one this computer is logged in to.
pub(super) fn subject(ctx: &Ctx, subject: &Subject) -> String {
    match subject {
        Subject::Here => ctx.words.risk_here().to_string(),
        Subject::Account { hub, account, .. } => {
            let login = HubAccount { hub: hub.clone(), account: account.clone() };
            if ctx.world.as_ref().is_some_and(|world| reach::mine(world, &login)) {
                ctx.words.risk_me(account.as_str())
            } else {
                account.to_string()
            }
        }
    }
}

/// The account a pause is of, as the pages name it; none for the machine's
/// own use.
fn named(ctx: &Ctx, of: &Subject) -> Option<String> {
    matches!(of, Subject::Account { .. }).then(|| subject(ctx, of))
}

/// Who set a pause, in a few words.
pub(super) fn cause(ctx: &Ctx, pause: &PauseState) -> String {
    match &pause.cause {
        Cause::Holder { account, .. } => ctx.words.risk_by_holder(account.as_str()),
        Cause::Event { .. } => ctx.words.risk_by_event().to_string(),
    }
}

pub struct RiskPage {
    crumbs: Vec<String>,
    key: Key,
    /// The login's directory as an assistance names it: none for the usual
    /// one.
    home: Option<PathBuf>,
    /// The holder the page acts as.
    by: HubAccount,
    pauses: Vec<PauseState>,
    auto_off: bool,
    events: Option<Vec<PauseEvent>>,
    events_failed: Option<String>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl RiskPage {
    /// `pauses` and `auto_off` as the login's machine last told them.
    pub fn new(
        mut crumbs: Vec<String>,
        key: Key,
        home: Option<PathBuf>,
        by: HubAccount,
        pauses: Vec<PauseState>,
        auto_off: bool,
        name: &str,
    ) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            key,
            home,
            by,
            pauses,
            auto_off,
            events: None,
            events_failed: None,
            list: List::default(),
            over: None,
            said: None,
        }
    }

    /// The page as it shows `events`, for the preview's scenes.
    #[cfg(feature = "preview")]
    pub(crate) fn with_events(mut self, events: Vec<PauseEvent>) -> Self {
        self.events = Some(events);
        self
    }

    fn read_events(&self) -> Ask {
        let (key, by) = (self.key.clone(), self.by.clone());
        Ask::new(move |world| async move {
            Came::Events(
                world.risk_events(key.written(), key.agent, key.dir, by).await.map_err(|error| error.to_string()),
            )
        })
    }

    fn pause(&self, ask: PauseAsk) -> Act {
        let (key, by) = (self.key.clone(), self.by.clone());
        Act::Ask(Ask::new(move |world| async move {
            Came::Pauses(
                world.risk_pause(key.written(), key.agent, key.dir, by, ask).await.map_err(|error| error.to_string()),
            )
        }))
    }

    /// Only Claude's checks pause a login by themselves.
    fn pauses_itself(&self) -> bool {
        self.key.agent.as_str() == "claude"
    }

    /// The pauses that hold now.
    fn held(&self) -> Vec<&PauseState> {
        self.pauses.iter().filter(|pause| pause.paused).collect()
    }

    /// What the keys go over, in the order it is drawn.
    fn items(&self) -> Vec<Under> {
        let mut items = Vec::new();
        if self.pauses_itself() {
            items.push(Under::Auto);
        }
        items.extend((0..self.held().len()).map(Under::Pause));
        for (at, event) in self.events.iter().flatten().enumerate() {
            items.extend((0..event.sealed.len()).map(|sealed| Under::Sealed(at, sealed)));
        }
        items
    }

    fn sealed(&self, event: usize, at: usize) -> Option<&SealedOn> {
        self.events.as_ref()?.get(event)?.sealed.get(at)
    }

    /// Whose use may be paused by hand: the machine's own, the accounts of
    /// this computer on the holder's network, and those the login assists.
    fn whose(&self, ctx: &Ctx) -> Vec<Item<Subject>> {
        let mut accounts: Vec<AccountName> = Vec::new();
        if let Some(world) = &ctx.world {
            let mine = reach::logins(world).into_iter().filter(|login| login.hub == self.by.hub);
            accounts.extend(mine.map(|login| login.account));
            let assisted = reach::assists(world, &self.key.machine, &self.key.agent, self.home.as_deref());
            let there = assisted.into_iter().filter(|(hub, _)| hub.hub == self.by.hub);
            accounts.extend(there.map(|(_, assist)| assist.account.clone()));
        }
        let mut subjects = vec![Subject::Here];
        for account in accounts {
            let subject = Subject::Account { hub: self.by.hub.clone(), account, opened: None };
            if !subjects.contains(&subject) {
                subjects.push(subject);
            }
        }
        let held = self.held();
        subjects
            .into_iter()
            .map(|one| {
                let paused = held.iter().any(|pause| one.covers(&pause.subject));
                Item::new(subject(ctx, &one), one).off(paused.then(|| ctx.words.risk_paused_already().to_string()))
            })
            .collect()
    }

    /// Enter on what the keys are on.
    fn act(&mut self, ctx: &Ctx, under: Under) -> Act {
        let words = &ctx.words;
        match under {
            // Turned on again at once; turned off after being asked.
            Under::Auto if self.auto_off => self.auto(false),
            Under::Auto => {
                let confirm =
                    Confirm::new(words.risk_auto_off_title(), words.risk_auto_off_what(), words.risk_turn_off());
                self.over = Some(Over::Auto(confirm.grave()));
                Act::Stay
            }
            // A pause is let go as it was seen: one set anew since is not let
            // go by this.
            Under::Pause(at) => {
                let Some(pause) = self.held().get(at).copied().cloned() else { return Act::Stay };
                let Ok(op) = fastctx_client::composer::watch_id() else { return Act::Stay };
                let what = words.risk_let_go_what(named(ctx, &pause.subject).as_deref());
                let confirm = Confirm::new(words.risk_let_go_title(), what, words.risk_let_go());
                let ask =
                    PauseAsk { subject: pause.subject, pause: false, version: Some(pause.version), op, as_seen: true };
                self.over = Some(Over::Sure(confirm, ask));
                Act::Stay
            }
            Under::Sealed(event, at) => {
                let Some(sealed) = self.sealed(event, at) else { return Act::Stay };
                if !sealed.archived {
                    self.said = Some((words.risk_archive_making().to_string(), false));
                    return Act::Stay;
                }
                let name = sealed.name.clone().unwrap_or_else(|| sealed.resident.to_string());
                let page = ArchivePage::new(
                    self.crumbs.clone(),
                    self.key.clone(),
                    self.by.clone(),
                    sealed.resident.clone(),
                    text::first_line(&name),
                );
                Act::Push(Page::View(Box::new(page)))
            }
        }
    }

    fn auto(&self, off: bool) -> Act {
        let (key, by) = (self.key.clone(), self.by.clone());
        Act::Ask(Ask::new(move |world| async move {
            Came::Pauses(
                world.risk_auto(key.written(), key.agent, key.dir, by, off).await.map_err(|error| error.to_string()),
            )
        }))
    }
}

impl View for RiskPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read_events()]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Pauses(Ok(pauses)) => {
                // Only the switch answers while no pause was asked for.
                if !matches!(self.over, Some(Over::Sure(..))) {
                    self.auto_off = !self.auto_off;
                }
                self.pauses = pauses;
                self.over = None;
                self.said = Some((words.usage_reset_done().to_string(), false));
                return Act::Ask(self.read_events());
            }
            Came::Pauses(Err(why)) => match &mut self.over {
                Some(Over::Sure(confirm, _) | Over::Auto(confirm)) => {
                    confirm.failed(crate::problem::said(&ctx.words, &why))
                }
                _ => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
            Came::Events(Ok(events)) => {
                self.events = Some(events);
                self.events_failed = None;
            }
            Came::Events(Err(why)) => self.events_failed = Some(why),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Whose(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(whose) => {
                        let Ok(op) = fastctx_client::composer::watch_id() else { return Act::Stay };
                        let who = named(ctx, &whose);
                        let what = words.risk_pause_what(who.as_deref());
                        let confirm = Confirm::new(words.risk_pause_title(), what, words.goal_pause());
                        let ask = PauseAsk { subject: whose, pause: true, version: None, op, as_seen: false };
                        self.over = Some(Over::Sure(confirm.grave(), ask));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Sure(confirm, ask)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let ask = ask.clone();
                        return self.pause(ask);
                    }
                }
                return Act::Stay;
            }
            Some(Over::Auto(confirm)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        return self.auto(true);
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        let items = self.items();
        if self.list.key(&key, items.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char('p') => {
                self.over = Some(Over::Whose(Menu::new(words.risk_pause_whose(), self.whose(ctx))));
                Act::Stay
            }
            KeyCode::Enter => match items.get(self.list.selected) {
                Some(under) => self.act(ctx, *under),
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let width = paint::column(area).width as usize;
        let mut rows = Vec::new();
        let mut item = 0;
        // Whether it pauses an account by itself, and what that means.
        if self.pauses_itself() {
            let on = if self.auto_off { words.kit_off() } else { words.kit_on() };
            rows.push(
                Row::new(Line::from(vec![
                    Span::styled(format!("{}   ", words.risk_auto()), muted),
                    Span::styled(on, look.text(Role::Text)),
                ]))
                .item(item),
            );
            let about = if self.auto_off { words.risk_auto_off_about() } else { words.risk_auto_on_about() };
            rows.extend(text::wrap_plain(about, faint, width).into_iter().map(|line| Row::new(line).item(item)));
            item += 1;
        }
        paint::open_section(&mut rows, paint::section(words.risk_paused(), look));
        let held = self.held();
        if held.is_empty() {
            rows.push(Row::new(quiet(ctx, words.risk_none_paused())));
        }
        for pause in &held {
            let left = Line::from(vec![
                Span::styled("◦  ", look.text(Role::Caution)),
                Span::styled(subject(ctx, &pause.subject), look.text(Role::Text)),
                Span::styled(format!("   {}", cause(ctx, pause)), muted),
            ]);
            let right = Line::from(Span::styled(clock(pause.since, ctx.now), faint));
            rows.push(Row::new(left).right(right).item(item));
            item += 1;
        }
        // What Claude's checks left: each stop, and what it sealed.
        if self.pauses_itself() {
            paint::open_section(&mut rows, paint::section(words.risk_events(), look));
            match (&self.events, &self.events_failed) {
                (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
                (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
                (Some(events), _) if events.is_empty() => rows.push(Row::new(quiet(ctx, words.risk_no_events()))),
                _ => {}
            }
            for event in self.events.iter().flatten() {
                let state = match &event.let_go {
                    Some(let_go) => Span::styled(words.risk_let_go_at(&clock(let_go.at, ctx.now)), faint),
                    None => Span::styled(words.risk_stands(), look.text(Role::Caution)),
                };
                let left = Line::from(vec![
                    Span::styled(format!("{}   ", clock(event.at, ctx.now)), muted),
                    Span::styled(subject(ctx, &event.subject), look.text(Role::Text)),
                    Span::styled(format!("   {}", words.risk_sealed_count(event.sealed.len())), muted),
                ]);
                rows.push(Row::new(left).right(Line::from(state)));
                for sealed in &event.sealed {
                    let name = sealed.name.clone().unwrap_or_else(|| sealed.resident.to_string());
                    let mut left = vec![Span::raw("   "), Span::styled(text::first_line(&name), look.text(Role::Text))];
                    if sealed.gone {
                        left.push(Span::styled(format!("   {}", words.risk_sealed_gone()), faint));
                    }
                    let archive = if sealed.archived { words.risk_key_archive() } else { words.risk_archive_short() };
                    let right = Line::from(vec![
                        Span::styled(format!("{}   ", clock(sealed.at, ctx.now)), faint),
                        Span::styled(archive, muted),
                    ]);
                    rows.push(Row::new(Line::from(left)).right(right).item(item));
                    item += 1;
                }
            }
        }
        self.list.clamp(item);
        let mut keys = Vec::new();
        match self.items().get(self.list.selected) {
            Some(Under::Auto) => keys.push(("Enter", words.kit_change())),
            Some(Under::Pause(_)) => keys.push(("Enter", words.risk_let_go())),
            Some(Under::Sealed(..)) => keys.push(("Enter", words.risk_key_archive())),
            None => {}
        }
        keys.push(("p", words.risk_key_pause()));
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right: Line::default(), rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Whose(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Sure(confirm, _) | Over::Auto(confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}

/// What was kept of a conversation a stop sealed: the turns about the stop,
/// read and no more.
pub struct ArchivePage {
    crumbs: Vec<String>,
    key: Key,
    by: HubAccount,
    resident: ResidentId,
    read: Option<Box<ArchiveRead>>,
    failed: Option<String>,
    events: Events,
}

struct Archived(Result<Box<ArchiveRead>, String>);

async fn archive(world: &fastctx_client::World, key: &Key, resident: &ResidentId, by: &HubAccount) -> Archived {
    let read = world.risk_archive(key.written(), resident.clone(), by.clone()).await;
    Archived(read.map(Box::new).map_err(|error| error.to_string()))
}

impl ArchivePage {
    pub fn new(mut crumbs: Vec<String>, key: Key, by: HubAccount, resident: ResidentId, name: String) -> Self {
        crumbs.push(name);
        Self { crumbs, key, by, resident, read: None, failed: None, events: Events::new(None) }
    }

    /// Whether the archive is still being made: it is read again by itself.
    fn making(&self) -> bool {
        self.read.as_ref().is_some_and(|read| read.made_at.is_none())
    }

    /// What is said above what was kept: how much of it is shown, and why
    /// it is short of the whole.
    fn head(&self, ctx: &Ctx, width: usize) -> Vec<Line<'static>> {
        let look = &ctx.look;
        let words = &ctx.words;
        let faint = look.text(Role::Faint);
        let caution = look.text(Role::Caution);
        let Some(read) = &self.read else {
            return match &self.failed {
                Some(why) => text::wrap_plain(&text::first_line(why), look.text(Role::Wrong), width),
                None => vec![Line::from(Span::styled(words.lines_reading(), faint))],
            };
        };
        if read.made_at.is_none() {
            return text::wrap_plain(words.risk_archive_being_made(), faint, width);
        }
        let mut lines = Vec::new();
        if read.found {
            lines.extend(text::wrap_plain(&words.risk_shown(read.earlier, read.later), faint, width));
        } else {
            lines.extend(text::wrap_plain(words.risk_not_found(), caution, width));
        }
        if read.cut {
            lines.extend(text::wrap_plain(words.risk_cut(), caution, width));
        }
        if !read.whole && !read.short.is_empty() {
            let reasons: Vec<String> = read.short.iter().map(|short| words.risk_short(short)).collect();
            lines.extend(text::wrap_plain(&words.risk_short_all(&reasons), caution, width));
        }
        lines
    }
}

impl View for ArchivePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let (key, resident, by) = (self.key.clone(), self.resident.clone(), self.by.clone());
        vec![Ask::new(move |world| async move { archive(&world, &key, &resident, &by).await })]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || !self.making() {
            return Vec::new();
        }
        let (key, resident, by) = (self.key.clone(), self.resident.clone(), self.by.clone());
        vec![Sub::new(format!("archive:{resident}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(Duration::from_secs(4)).await;
                if !tell.tell(archive(&world, &key, &resident, &by).await) {
                    return;
                }
            }
        })]
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(archived) = got.downcast::<Archived>() else { return Act::Stay };
        match archived.0 {
            Ok(read) => {
                // Read again while it is made, what is shown stays as it is
                // until it changed.
                if self.read.as_ref().is_none_or(|had| had.events != read.events) {
                    self.events.set(None, read.events.clone());
                }
                self.read = Some(read);
                self.failed = None;
            }
            Err(why) if self.read.is_none() => self.failed = Some(why),
            Err(_) => {}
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
        let head = self.head(ctx, parts.body.width as usize);
        let buffer = frame.buffer_mut();
        let right = match &self.read {
            Some(read) => {
                Line::from(Span::styled(words.risk_sealed_at(&clock(read.sealed_at, ctx.now)), look.text(Role::Muted)))
            }
            None => Line::default(),
        };
        paint::header(buffer, parts.header, look, &self.crumbs, &right);
        // No more than a third of the page says what is short of the whole.
        let taken = (head.len() as u16).min((parts.body.height / 3).max(1));
        for (offset, line) in head.iter().take(taken as usize).enumerate() {
            let y = parts.body.y + offset as u16;
            paint::line(buffer, parts.body.x, y, parts.body.width, line, &Line::default(), false, look);
        }
        let under = taken + 1;
        let body =
            Rect { y: parts.body.y + under, height: (parts.body.height + 1).saturating_sub(under), ..parts.body };
        if !self.events.is_empty() {
            self.events.draw(ctx, buffer, body);
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.events.has_tools() {
            keys.push(("Ctrl+O", words.key_details(self.events.details())));
        }
        keys.push(("Esc", words.kit_back()));
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
