//! What agents changed on the user's machines: the files the World's `run`
//! touched, as each machine's book of deeds tells them, by the conversation
//! that did it or by the machine it was done on, over a span the keys `[`
//! and `]` change. A file is read as it is now; a conversation is opened;
//! a Codex session the World did not start is brought in to be held.

use std::collections::BTreeMap;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::access::Written;
use fastctx_types::activity_book::{BookAnswer, BookQuery, Deed, TouchHow};
use fastctx_types::town::MachineWho;
use fastctx_types::{Address, MachineName, ResidentId};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::file_row::{self, Columns, FileLine, Mark};
use crate::kit::find;
use crate::kit::narrow::Narrow;
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Page, Sheet, field, quiet, talk, wrong};
use crate::paint::Row;
use crate::view::{Ask, Got, Sub, View};
use crate::{text, who};

/// How far back the deeds are asked for, in days.
const SPANS: [u64; 4] = [1, 7, 30, 90];

/// The most deeds a machine tells at once.
const DEEDS: u32 = 2_000;

/// What the machines told: each one's deeds, or why it told none.
struct Came {
    days: u64,
    told: Vec<(MachineName, Result<Vec<Deed>, String>)>,
}

/// A conversation was brought in, or not.
struct Brought(Result<(), String>);

/// One file some deeds touched.
struct File {
    machine: MachineName,
    path: String,
    how: TouchHow,
    added: u64,
    removed: u64,
    times: usize,
    at: Timestamp,
    /// Who touched it last, where the files are listed by machine.
    by: String,
    /// The deeds that touched it, as places in the page's deeds.
    deeds: Vec<usize>,
}

/// The files of one conversation, or of one machine.
struct Group {
    /// The conversation, where the group is one's and the World holds it.
    talk: Option<Address>,
    /// A Codex session on this computer the World does not hold, which can
    /// be brought in.
    outside: Option<ResidentId>,
    name: String,
    about: String,
    files: Vec<File>,
    /// The deeds of the group, as places in the page's deeds.
    deeds: Vec<usize>,
}

/// How many deeds the sheet beside the list tells.
const DEEDS_SHOWN: usize = 10;

/// Who did a deed: the conversation as the World tells it now, else the
/// session as the book names it, else its agent.
struct Doer {
    address: Option<Address>,
    named: String,
    agent: String,
}

fn doer(ctx: &Ctx, deed: &Deed) -> Doer {
    let address = deed.session.as_deref().and_then(|session| {
        let (resident, on) = session.rsplit_once('@')?;
        Some(Address { resident: resident.parse().ok()?, machine: on.parse().ok()? })
    });
    let standing = address.as_ref().and_then(|address| who::standing(ctx, address));
    let agent = deed.agent.as_ref().map(|agent| ctx.words.agent(agent.as_str())).unwrap_or_default();
    let named = match (standing, &deed.session) {
        (Some(resident), _) => who::talk_name(resident),
        (None, Some(session)) => session.clone(),
        (None, None) => agent.clone(),
    };
    Doer { address, named, agent }
}

/// The thing the keys are on.
enum Under<'a> {
    Group(&'a Group),
    File(&'a File),
}

/// A file of any machine asked for by its path: the machine, then the path.
enum Over {
    Machine(Menu<Written>),
    Path(Written, Form),
}

pub struct ActivityPage {
    /// The place in `SPANS` of how far back is asked.
    span: usize,
    by_machine: bool,
    deeds: Vec<(MachineName, Deed)>,
    /// The machines that told nothing, and why.
    untold: Vec<(MachineName, String)>,
    read: bool,
    narrow: Narrow,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl Default for ActivityPage {
    fn default() -> Self {
        Self {
            span: 1,
            by_machine: false,
            deeds: Vec::new(),
            untold: Vec::new(),
            read: false,
            narrow: Narrow::default(),
            list: List::default(),
            over: None,
            said: None,
        }
    }
}

/// Asks every machine that answers for its deeds of the last `days` days.
async fn deeds(world: &World, machines: Vec<Written>, days: u64) -> Came {
    let to = Timestamp::now() + jiff::SignedDuration::from_secs(60);
    let from = to - jiff::SignedDuration::from_hours(days as i64 * 24);
    let mut told = Vec::new();
    for machine in machines {
        let name = machine.name.clone();
        let query = BookQuery::Deeds { from, to, limit: DEEDS };
        told.push((
            name,
            match world.book(Some(machine), query).await {
                Ok(BookAnswer::Deeds { deeds, .. }) => Ok(deeds),
                Ok(_) => Ok(Vec::new()),
                Err(error) => Err(error.to_string()),
            },
        ));
    }
    Came { days, told }
}

impl ActivityPage {
    pub fn new() -> Self {
        Self::default()
    }

    fn machines(ctx: &Ctx) -> Vec<Written> {
        ctx.world
            .iter()
            .flat_map(|world| world.who.machines.iter())
            .filter(|machine| matches!(machine, MachineWho::Answered { .. }))
            .map(|machine| machine.written())
            .collect()
    }

    fn ask(&self, ctx: &Ctx) -> Ask {
        let (machines, days) = (Self::machines(ctx), SPANS[self.span]);
        Ask::new(move |world| async move { deeds(&world, machines, days).await })
    }

    /// The files touched, in groups: by conversation, the one that touched
    /// a file last first; or by machine.
    fn groups(&self, ctx: &Ctx) -> Vec<Group> {
        let words = &ctx.words;
        let here = ctx.world.as_ref().map(|world| world.here.clone());
        let query = self.narrow.query();
        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        for (index, (machine, deed)) in self.deeds.iter().enumerate() {
            let at = deed.ended.unwrap_or(deed.began);
            let Doer { address, named, agent } = doer(ctx, deed);
            for touched in &deed.touched {
                if find::score(query, &touched.path).is_none() {
                    continue;
                }
                let key = if self.by_machine { machine.to_string() } else { format!("{named}\u{0}{:?}", deed.session) };
                let group = groups.entry(key).or_insert_with(|| {
                    if self.by_machine {
                        Group {
                            talk: None,
                            outside: None,
                            name: machine.to_string(),
                            about: String::new(),
                            files: Vec::new(),
                            deeds: Vec::new(),
                        }
                    } else {
                        let on = address.as_ref().map(|address| address.machine.to_string()).unwrap_or_default();
                        // A Codex session of this computer that the World
                        // does not hold can be brought in.
                        let outside = (!deed.held
                            && deed.agent.as_ref().is_some_and(|agent| agent.as_str() == "codex")
                            && address.as_ref().map(|address| &address.machine) == here.as_ref())
                        .then(|| address.as_ref().map(|address| address.resident.clone()))
                        .flatten();
                        let mut about =
                            [agent.clone(), on].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
                        if !deed.held {
                            about.push(words.activity_not_held().to_string());
                        }
                        Group {
                            talk: address.clone().filter(|_| deed.held),
                            outside,
                            name: named.clone(),
                            about: about.join(" · "),
                            files: Vec::new(),
                            deeds: Vec::new(),
                        }
                    }
                });
                let file =
                    match group.files.iter_mut().find(|file| file.machine == *machine && file.path == touched.path) {
                        Some(file) => file,
                        None => {
                            group.files.push(File {
                                machine: machine.clone(),
                                path: touched.path.clone(),
                                how: touched.how,
                                added: 0,
                                removed: 0,
                                times: 0,
                                at,
                                by: named.clone(),
                                deeds: Vec::new(),
                            });
                            group.files.last_mut().expect("just pushed")
                        }
                    };
                file.added += u64::from(touched.added.unwrap_or(0));
                file.removed += u64::from(touched.removed.unwrap_or(0));
                file.times += 1;
                file.deeds.push(index);
                if at >= file.at {
                    file.at = at;
                    file.how = touched.how;
                    file.by = named.clone();
                }
                if group.deeds.last() != Some(&index) {
                    group.deeds.push(index);
                }
            }
        }
        let mut groups: Vec<Group> = groups.into_values().collect();
        for group in &mut groups {
            group.files.sort_by_key(|file| std::cmp::Reverse(file.at));
        }
        groups.sort_by_key(|group| std::cmp::Reverse(group.files.first().map(|file| file.at)));
        groups
    }

    fn under<'a>(groups: &'a [Group], selected: usize) -> Option<Under<'a>> {
        let mut at = 0;
        for group in groups {
            if at == selected {
                return Some(Under::Group(group));
            }
            at += 1;
            if let Some(file) = group.files.get(selected.wrapping_sub(at)) {
                return Some(Under::File(file));
            }
            at += group.files.len();
        }
        None
    }

    /// What the sheet beside the list says of what the keys are on: a
    /// file's changes, or a group's files, and the commands that did them,
    /// the latest first.
    fn side(&self, ctx: &Ctx, under: &Under<'_>, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows = Vec::new();
        let places = match under {
            Under::File(file) => {
                rows.extend(text::wrap_plain(&file.path, look.text(Role::Link), width).into_iter().map(Row::new));
                rows.push(Row::new(quiet(ctx, file.machine.to_string())));
                rows.push(Row::blank());
                let how = match file.how {
                    TouchHow::Added => words.changes_added(),
                    TouchHow::Changed => words.changes_changed(),
                    TouchHow::Removed => words.changes_removed(),
                    TouchHow::Copied => words.activity_copied(),
                };
                rows.push(field(ctx, words.activity_side_how(), plain(how.to_string())));
                rows.push(field(ctx, words.activity_side_lines(), counted(ctx, file.added, file.removed)));
                let last = format!("{} · {}", words.ago(file.at, ctx.now), file.by);
                rows.push(field(ctx, words.activity_side_last(), plain(last)));
                &file.deeds
            }
            Under::Group(group) => {
                let bold = look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD);
                rows.extend(text::wrap_plain(&group.name, bold, width).into_iter().map(Row::new));
                if !group.about.is_empty() {
                    rows.push(Row::new(quiet(ctx, group.about.clone())));
                }
                rows.push(Row::blank());
                let (added, removed) = group
                    .files
                    .iter()
                    .fold((0, 0), |(added, removed), file| (added + file.added, removed + file.removed));
                let mut files = plain(format!("{}   ", words.files_count(group.files.len())));
                files.extend(counted(ctx, added, removed));
                rows.push(field(ctx, words.activity_side_files(), files));
                let machines: std::collections::BTreeSet<&str> =
                    group.files.iter().map(|file| file.machine.as_str()).collect();
                rows.push(field(ctx, words.machines(), plain(machines.into_iter().collect::<Vec<_>>().join(" · "))));
                &group.deeds
            }
        };
        let mut deeds: Vec<&Deed> =
            places.iter().filter_map(|place| self.deeds.get(*place)).map(|(_, deed)| deed).collect();
        deeds.sort_by_key(|deed| std::cmp::Reverse(deed.began));
        rows.push(Row::blank());
        rows.push(Row::new(quiet(ctx, words.activity_side_deeds(deeds.len()))));
        for deed in deeds.iter().take(DEEDS_SHOWN) {
            let head = Line::from(vec![
                Span::styled(crate::words::clock(deed.began, ctx.now), look.text(Role::Faint)),
                Span::raw("  "),
                Span::styled(doer(ctx, deed).named, look.text(Role::Muted)),
            ]);
            // A file's own lines in that command; a group's, how many files.
            let right = match under {
                Under::File(file) => deed
                    .touched
                    .iter()
                    .find(|touched| touched.path == file.path)
                    .map(|touched| {
                        counted(ctx, u64::from(touched.added.unwrap_or(0)), u64::from(touched.removed.unwrap_or(0)))
                    })
                    .unwrap_or_default(),
                Under::Group(_) => {
                    vec![Span::styled(words.files_count(deed.touched.len()), look.text(Role::Faint))]
                }
            };
            rows.push(Row::new(head).right(Line::from(right)));
            let script = format!("  {}", text::first_line(&deed.script));
            rows.push(Row::new(Line::from(Span::styled(script, look.text(Role::Text)))));
        }
        if deeds.len() > DEEDS_SHOWN {
            rows.push(Row::new(quiet(ctx, words.more_rows(deeds.len() - DEEDS_SHOWN))));
        }
        rows
    }
}

/// `+added −removed`, each in its colour.
fn counted(ctx: &Ctx, added: u64, removed: u64) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!("+{added}"), ctx.look.text(Role::Alive)),
        Span::styled(format!(" −{removed}"), ctx.look.text(Role::Wrong)),
    ]
}

impl View for ActivityPage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        vec![self.ask(ctx)]
    }

    fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        let (machines, days) = (Self::machines(ctx), SPANS[self.span]);
        // Asked again as time passes, and of the machines that answer then.
        vec![Sub::new(format!("deeds:{days}:{}", machines.len()), move |world, tell| async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                if !tell.tell(deeds(&world, machines.clone(), days).await) {
                    return;
                }
            }
        })]
    }

    fn typing(&self) -> bool {
        self.narrow.typing() || self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Machine(menu)) => menu.paste(&pasted),
            Some(Over::Path(_, form)) => form.paste(&pasted),
            None => {
                if self.narrow.paste(&pasted) {
                    self.list.selected = 0;
                }
            }
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match got.downcast::<Came>() {
            Ok(came) => {
                // An answer for a span no longer shown is dropped.
                if came.days == SPANS[self.span] {
                    self.read = true;
                    self.deeds.clear();
                    self.untold.clear();
                    for (machine, told) in came.told {
                        match told {
                            Ok(deeds) => self.deeds.extend(deeds.into_iter().map(|deed| (machine.clone(), deed))),
                            Err(why) => self.untold.push((machine, why)),
                        }
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        if let Ok(brought) = got.downcast::<Brought>() {
            match brought.0 {
                Ok(()) => {
                    self.said = Some((words.activity_brought().to_string(), false));
                    return Act::Ask(self.ask(ctx));
                }
                Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Machine(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(machine) => {
                        let fields = vec![
                            Field::text("path", words.attach_path(), "").hint(words.activity_path_hint()).needed(),
                        ];
                        let form = Form::new(words.activity_open_file(), words.key_open(), fields);
                        self.over = Some(Over::Path(machine, form));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Path(machine, form)) => {
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        let path = form.text("path").trim_matches('"').to_string();
                        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                        let page =
                            crate::places::file::page(vec![words.activity().to_string(), name], machine.clone(), path);
                        self.over = None;
                        return Act::Push(page);
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        if self.narrow.key(&key) {
            self.list.selected = 0;
            return Act::Stay;
        }
        let groups = self.groups(ctx);
        let count = groups.iter().map(|group| 1 + group.files.len()).sum();
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => Act::Quit,
            KeyCode::Char('g') => {
                self.by_machine = !self.by_machine;
                self.list.selected = 0;
                Act::Stay
            }
            // Any file of a machine that answers, by its path.
            KeyCode::Char('o') => {
                let machines: Vec<Item<Written>> =
                    Self::machines(ctx).into_iter().map(|machine| Item::new(machine.to_string(), machine)).collect();
                self.over = Some(Over::Machine(Menu::new(words.where_pick_machine(), machines).finding()));
                Act::Stay
            }
            KeyCode::Char('[') | KeyCode::Char(']') => {
                let span = if key.code == KeyCode::Char('[') {
                    self.span.saturating_sub(1)
                } else {
                    (self.span + 1).min(SPANS.len() - 1)
                };
                if span == self.span {
                    return Act::Stay;
                }
                self.span = span;
                self.read = false;
                self.list.selected = 0;
                Act::Ask(self.ask(ctx))
            }
            KeyCode::Enter => match Self::under(&groups, self.list.selected) {
                Some(Under::File(file)) if file.how != TouchHow::Removed => {
                    let name = file.path.rsplit(['/', '\\']).next().unwrap_or(&file.path).to_string();
                    let crumbs = vec![words.activity().to_string(), name];
                    Act::Push(crate::places::file::page(crumbs, Written::from(&file.machine), file.path.clone()))
                }
                Some(Under::Group(Group { talk: Some(address), .. })) if ctx.conversations => {
                    let here = ctx.world.as_ref().map(|world| world.here.clone());
                    match who::standing(ctx, address) {
                        Some(resident) => {
                            Act::Push(Page::Talk(Box::new(talk::TalkPage::new(resident.clone(), None, here))))
                        }
                        None => Act::Stay,
                    }
                }
                _ => Act::Stay,
            },
            KeyCode::Char('i') => match Self::under(&groups, self.list.selected) {
                Some(Under::Group(Group { outside: Some(resident), .. })) => {
                    let resident = resident.clone();
                    self.said = Some((words.kit_working().to_string(), false));
                    Act::Ask(Ask::new(move |world| async move {
                        Brought(world.bring_in(resident).await.map_err(|error| error.to_string()))
                    }))
                }
                _ => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let groups = self.groups(ctx);
        let room = crate::pages::sheet_width(area);
        let width = crate::pages::width_beside(area);
        // By conversation, the machine goes with a file; by machine, who
        // touched it last. With a sheet beside, that is said there.
        let lines: Vec<Vec<FileLine<'_>>> = groups
            .iter()
            .map(|group| {
                group
                    .files
                    .iter()
                    .map(|file| FileLine {
                        mark: match file.how {
                            TouchHow::Added => Mark::Added,
                            TouchHow::Changed => Mark::Changed,
                            TouchHow::Removed => Mark::Removed,
                            TouchHow::Copied => Mark::Copied,
                        },
                        path: &file.path,
                        beside: room
                            .is_none()
                            .then(|| if self.by_machine { file.by.clone() } else { file.machine.to_string() }),
                        added: file.added,
                        removed: file.removed,
                        times: file.times,
                        at: file.at,
                    })
                    .collect()
            })
            .collect();
        let columns = Columns::of(ctx, lines.iter().flatten(), 2, width);
        let mut rows = self.narrow.rows(ctx);
        if groups.is_empty() {
            rows.push(Row::new(match self.read {
                false => quiet(ctx, words.lines_reading()),
                true if self.narrow.is_on() => quiet(ctx, words.kit_none_found()),
                true => quiet(ctx, words.activity_quiet()),
            }));
        }
        let mut item = 0;
        for (group, files) in groups.iter().zip(&lines) {
            if item > 0 {
                rows.push(Row::blank());
            }
            let (added, removed) =
                group.files.iter().fold((0, 0), |(added, removed), file| (added + file.added, removed + file.removed));
            let left = Line::from(vec![
                Span::styled(group.name.clone(), look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD)),
                Span::styled(format!("   {}", group.about), look.text(Role::Muted)),
            ]);
            let mut right =
                vec![Span::styled(format!("{}   ", words.files_count(group.files.len())), look.text(Role::Faint))];
            right.extend(counted(ctx, added, removed));
            rows.push(Row::new(left).right(Line::from(right)).item(item));
            item += 1;
            for file in files {
                rows.push(file_row::row(ctx, file, &columns, 2, width).item(item));
                item += 1;
            }
        }
        if !self.untold.is_empty() {
            let machines: Vec<String> = self.untold.iter().map(|(machine, _)| machine.to_string()).collect();
            rows.push(Row::blank());
            rows.push(Row::new(quiet(ctx, words.now_untold(&machines.join("、")))));
        }
        self.list.clamp(item);
        let said = format!(
            "{}  ·  {}",
            words.activity_span(SPANS[self.span]),
            if self.by_machine { words.activity_by_machine() } else { words.activity_by_talk() }
        );
        let right = Line::from(Span::styled(said, look.text(Role::Muted)));
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            match Self::under(&groups, self.list.selected) {
                Some(Under::File(file)) if file.how != TouchHow::Removed => {
                    keys.push(("Enter", words.files_key_content()));
                }
                Some(Under::Group(Group { talk: Some(_), .. })) => keys.push(("Enter", words.key_talk())),
                Some(Under::Group(Group { outside: Some(_), .. })) => keys.push(("i", words.activity_bring_in())),
                _ => {}
            }
            keys.push(("g", if self.by_machine { words.activity_by_talk() } else { words.activity_by_machine() }));
            keys.push(("o", words.activity_open_file()));
            keys.push(("[ ]", words.activity_key_span()));
            keys.push(("/", words.key_narrow()));
            keys.push(("Tab", words.key_places()));
            keys.push(("q", words.key_quit()));
        }
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let beside = match (Self::under(&groups, self.list.selected), room) {
            (Some(under), Some(room)) => self.side(ctx, &under, room),
            _ => Vec::new(),
        };
        let page = Sheet { place: Some(Place::Activity), crumbs: Vec::new(), right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        self.narrow.caret(ctx, frame, area);
        match &mut self.over {
            Some(Over::Machine(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Path(_, form)) => form.draw_panel(ctx, frame, area, None),
            None => {}
        }
    }
}
