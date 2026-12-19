//! What agents changed on the user's machines: the files the World's `run`
//! touched, as each machine's book of deeds tells them, by the conversation
//! that did it or by the machine it was done on, over a span the keys `[`
//! and `]` change. A file is read as it is now; a conversation is opened;
//! a Codex session the World did not start is brought in to be held.

mod books;

use books::Came;
use std::collections::{BTreeMap, BTreeSet};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::Written;
use fastctx_types::activity_book::{Deed, TouchHow};
use fastctx_types::town::MachineWho;
use fastctx_types::{Address, ResidentId};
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
use crate::kit::folders::{FolderPick, Picked};
use crate::kit::narrow::Narrow;
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Page, Sheet, field, quiet, talk, wrong};
use crate::paint::Row;
use crate::view::{Ask, Got, Sub, View};
use crate::{text, who};

/// How far back the deeds are asked for, in days.
const SPANS: [u64; 4] = [1, 7, 30, 90];

/// A conversation was brought in, or not.
struct Brought(Result<(), String>);

/// One file some deeds touched.
struct File {
    machine: Written,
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
    Machine(Menu<Written>, bool),
    Path(Written, Form),
    Files(Written, Box<FolderPick>),
}

pub struct ActivityPage {
    /// The place in `SPANS` of how far back is asked.
    span: usize,
    by_machine: bool,
    deeds: Vec<(Written, Deed)>,
    untold: BTreeSet<Written>,
    answered: BTreeSet<Written>,
    limited: BTreeSet<Written>,
    more: BTreeSet<Written>,
    pages: usize,
    revision: u64,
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
            untold: BTreeSet::new(),
            answered: BTreeSet::new(),
            limited: BTreeSet::new(),
            more: BTreeSet::new(),
            pages: 1,
            revision: 0,
            narrow: Narrow::default(),
            list: List::default(),
            over: None,
            said: None,
        }
    }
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

    fn refresh(&mut self) {
        self.revision += 1;
        self.answered.clear();
    }

    /// The files touched, in groups: by conversation, the one that touched
    /// a file last first; or by machine.
    fn groups(&self, ctx: &Ctx) -> Vec<Group> {
        let words = &ctx.words;
        let here = ctx.world.as_ref().map(|world| world.here.clone());
        let query = self.narrow.query();
        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        let mut positions = BTreeMap::new();
        for (index, (machine, deed)) in self.deeds.iter().enumerate() {
            let at = deed.ended.unwrap_or(deed.began);
            let Doer { address, named, agent } = doer(ctx, deed);
            for touched in &deed.touched {
                if find::score(query, &touched.path).is_none() {
                    continue;
                }
                let key = if self.by_machine { machine.to_string() } else { format!("{named}\u{0}{:?}", deed.session) };
                let position = positions.entry((key.clone(), machine, &touched.path));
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
                let index_in_group = position.or_insert_with(|| {
                    let next = group.files.len();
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
                    next
                });
                let file = &mut group.files[*index_in_group];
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
                let machines: BTreeSet<String> = group.files.iter().map(|file| file.machine.to_string()).collect();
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
    fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        vec![books::follow(Self::machines(ctx), SPANS[self.span], self.pages, self.revision)]
    }

    fn typing(&self) -> bool {
        self.narrow.typing() || self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Machine(menu, _)) => menu.paste(&pasted),
            Some(Over::Files(_, pick)) => return pick.paste(&pasted).map_or(Act::Stay, Act::Ask),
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
                let Came { revision, machine, read } = *came;
                if revision != self.revision || !Self::machines(ctx).contains(&machine) {
                    return Act::Stay;
                }
                self.deeds.retain(|(source, _)| source != &machine);
                self.answered.insert(machine.clone());
                self.untold.remove(&machine);
                self.more.remove(&machine);
                self.limited.remove(&machine);
                match read {
                    Ok(page) => {
                        if page.more {
                            self.more.insert(machine.clone());
                        }
                        if page.limited {
                            self.limited.insert(machine.clone());
                        }
                        self.deeds.extend(page.deeds.into_iter().map(|deed| (machine.clone(), deed)));
                    }
                    Err(_) => {
                        self.untold.insert(machine);
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let got = if let Some(Over::Files(_, pick)) = &mut self.over {
            match pick.got(got) {
                Ok(()) => return Act::Stay,
                Err(got) => got,
            }
        } else {
            got
        };
        if let Ok(brought) = got.downcast::<Brought>() {
            match brought.0 {
                Ok(()) => {
                    self.said = Some((words.activity_brought().to_string(), false));
                    self.refresh();
                }
                Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Files(machine, pick)) => {
                match pick.key(ctx, &key) {
                    Picked::Left => self.over = None,
                    Picked::Nothing | Picked::Took(None) => {}
                    Picked::Ask(ask) => return Act::Ask(ask),
                    Picked::Took(Some(path)) => {
                        let crumbs = vec![words.activity().to_owned(), super::file::leaf(&path).to_owned()];
                        return Act::Push(super::file::page(crumbs, machine.clone(), path));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Machine(menu, browse)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(machine) if *browse => {
                        let (pick, ask) = FolderPick::files(words.activity_browse(), machine.clone());
                        self.over = Some(Over::Files(machine, Box::new(pick)));
                        return Act::Ask(ask);
                    }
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
            KeyCode::Char('o' | 'f') => {
                let machines: Vec<Item<Written>> =
                    Self::machines(ctx).into_iter().map(|machine| Item::new(machine.to_string(), machine)).collect();
                self.over = Some(Over::Machine(
                    Menu::new(words.where_pick_machine(), machines).finding(),
                    key.code == KeyCode::Char('f'),
                ));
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
                self.pages = 1;
                self.deeds.clear();
                self.untold.clear();
                self.more.clear();
                self.limited.clear();
                self.refresh();
                self.list.selected = 0;
                Act::Stay
            }
            KeyCode::Char('m') if !self.more.is_empty() && self.answered.len() >= Self::machines(ctx).len() => {
                self.pages += 1;
                self.refresh();
                Act::Stay
            }
            KeyCode::Char('r') => {
                self.refresh();
                Act::Stay
            }
            KeyCode::Enter => match Self::under(&groups, self.list.selected) {
                Some(Under::File(file)) if file.how != TouchHow::Removed => {
                    let name = file.path.rsplit(['/', '\\']).next().unwrap_or(&file.path).to_string();
                    let crumbs = vec![words.activity().to_string(), name];
                    Act::Push(crate::places::file::page(crumbs, file.machine.clone(), file.path.clone()))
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
        let active: BTreeSet<_> = Self::machines(ctx).into_iter().collect();
        self.deeds.retain(|(source, _)| active.contains(source));
        for sources in [&mut self.more, &mut self.limited, &mut self.answered, &mut self.untold] {
            sources.retain(|source| active.contains(source));
        }
        let pending = active.len().saturating_sub(self.answered.len());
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
        if pending > 0 {
            rows.push(Row::new(quiet(ctx, format!("{} · {pending}", words.lines_reading()))));
        }
        if !self.limited.is_empty() || !self.more.is_empty() || !self.untold.is_empty() {
            rows.push(Row::new(quiet(ctx, words.activity_partial())));
        } else if groups.is_empty() && pending == 0 {
            let note = if self.narrow.is_on() { words.kit_none_found() } else { words.activity_quiet() };
            rows.push(Row::new(quiet(ctx, note)));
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
            let machines: Vec<String> = self.untold.iter().map(ToString::to_string).collect();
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
            if !self.more.is_empty() && pending == 0 {
                keys.push(("m", words.activity_more()));
            }
            if !self.untold.is_empty() {
                keys.push(("r", words.activity_retry()));
            }
            keys.push(("g", if self.by_machine { words.activity_by_talk() } else { words.activity_by_machine() }));
            keys.push(("f", words.activity_browse()));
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
            Some(Over::Machine(menu, _)) => menu.draw(ctx, frame, area),
            Some(Over::Files(_, pick)) => pick.draw(ctx, frame, area),
            Some(Over::Path(_, form)) => form.draw_panel(ctx, frame, area, None),
            None => {}
        }
    }
}
