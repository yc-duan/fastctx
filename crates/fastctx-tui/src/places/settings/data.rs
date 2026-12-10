//! What Fastctx keeps on this computer (the settings' 本机数据): how much in
//! all and by kind; each conversation's part, to see and delete; how long
//! full command output stays; emptying what is kept only to be quicker.
//! What was last measured shows at once while it is measured again.

use std::collections::BTreeSet;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::data::{
    ConversationSpace, DataCall, DataReply, Deletion, DeletionOutcome, Group, HostRecord, OUTPUT_DAYS, Space,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Sheet, led, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// The lists conversations are in, in the order they are shown.
const GROUPS: [Group; 3] = [Group::Listed, Group::Removed, Group::Elsewhere];

enum Came {
    /// What was last measured (`fresh` false), or a new measure.
    Listed {
        fresh: bool,
        space: Result<Option<Box<Space>>, String>,
    },
    Days(Result<(u32, Option<String>), String>),
    Cleared(Result<u64, String>),
    Deleted(Result<Vec<Deletion>, String>),
}

/// What the keys may be on.
#[derive(Clone, PartialEq)]
enum Spot {
    Output,
    Cache,
    Talk(String),
}

enum Over {
    Days(Menu<u32>),
    Delete(Vec<String>, Confirm),
}

pub(super) struct DataPage {
    crumbs: Vec<String>,
    space: Option<Box<Space>>,
    /// A new measure is under way.
    measuring: bool,
    /// Why the last measure failed.
    failed: Option<String>,
    ticked: BTreeSet<String>,
    /// The conversations whose parts are shown under them, where no sheet
    /// beside the list says them.
    open: BTreeSet<String>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

/// Asks what is kept here: what was last measured, or a new measure.
fn listing(fresh: bool) -> Ask {
    Ask::new(move |world| async move {
        let space = match world.data(DataCall::List { kept: !fresh }).await {
            Ok(DataReply::Listed(space)) => Ok(Some(space)),
            Ok(DataReply::Unmeasured) => Ok(None),
            Ok(other) => Err(format!("{other:?}")),
            Err(error) => Err(error.to_string()),
        };
        Came::Listed { fresh, space }
    })
}

/// The conversations as they are listed: list by list, the largest first.
fn talks(space: &Space) -> Vec<&ConversationSpace> {
    GROUPS
        .iter()
        .flat_map(|group| {
            let mut of: Vec<&ConversationSpace> =
                space.conversations.iter().filter(|talk| talk.group == *group).collect();
            of.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
            of
        })
        .collect()
}

/// Command output is kept without end: there is nothing to choose.
fn unlimited(space: &Space) -> bool {
    space.output_retention.as_deref() == Some("unlimited")
}

/// Everything kept here, the agents' own records of its conversations too.
fn total(space: &Space) -> u64 {
    let kinds = &space.kinds;
    kinds.conversations + kinds.host_records + kinds.command_output + kinds.cache + kinds.program + kinds.other
}

impl DataPage {
    pub(super) fn new(crumbs: Vec<String>) -> Self {
        Self {
            crumbs,
            space: None,
            measuring: true,
            failed: None,
            ticked: BTreeSet::new(),
            open: BTreeSet::new(),
            list: List::default(),
            over: None,
            said: None,
        }
    }

    fn spots(&self) -> Vec<Spot> {
        let Some(space) = &self.space else { return Vec::new() };
        let mut spots = Vec::new();
        if !unlimited(space) {
            spots.push(Spot::Output);
        }
        spots.push(Spot::Cache);
        spots.extend(talks(space).into_iter().map(|talk| Spot::Talk(talk.name.clone())));
        spots
    }

    fn talk(&self, name: &str) -> Option<&ConversationSpace> {
        self.space.as_ref()?.conversations.iter().find(|talk| talk.name == name)
    }

    /// The conversations an act is for: those ticked, else the one the keys
    /// are on.
    fn picked(&self) -> Vec<String> {
        if !self.ticked.is_empty() {
            return self.ticked.iter().cloned().collect();
        }
        match self.spots().get(self.list.selected) {
            Some(Spot::Talk(name)) => vec![name.clone()],
            _ => Vec::new(),
        }
    }

    /// Asks before deleting `names`; says why not where one cannot be.
    fn delete(&mut self, ctx: &Ctx, names: Vec<String>) {
        let words = &ctx.words;
        let Some(space) = &self.space else { return };
        let chosen: Vec<&ConversationSpace> =
            space.conversations.iter().filter(|talk| names.contains(&talk.name)).collect();
        if let Some(held) = chosen.iter().find_map(|talk| talk.held.as_ref()) {
            self.said = Some((text::first_line(held), true));
            return;
        }
        if chosen.is_empty() {
            return;
        }
        let guests = chosen.iter().filter(|talk| talk.group == Group::Elsewhere).count();
        let confirm = Confirm::new(
            words.data_delete_title(chosen.len()),
            words.data_delete_what(chosen.len() - guests, guests),
            words.data_delete_go(),
        )
        .grave();
        self.over = Some(Over::Delete(names, confirm));
    }

    /// What came of deleting, said under the page.
    fn deleted(&self, ctx: &Ctx, deletions: &[Deletion]) -> (String, bool) {
        let words = &ctx.words;
        let named =
            |name: &str| self.talk(name).and_then(|talk| talk.title.clone()).unwrap_or_else(|| name.to_string());
        let refused = deletions.iter().find_map(|deletion| match &deletion.outcome {
            DeletionOutcome::Refused { why } | DeletionOutcome::Failed { why } => Some((&deletion.name, why)),
            DeletionOutcome::Deleted { .. } => None,
        });
        if let Some((name, why)) = refused {
            return (words.data_refused(&named(name), &text::first_line(why)), true);
        }
        let freed = deletions
            .iter()
            .map(|deletion| match &deletion.outcome {
                DeletionOutcome::Deleted { bytes, .. } => *bytes,
                _ => 0,
            })
            .sum();
        (words.data_deleted(deletions.len(), &text::size(freed)), false)
    }
}

/// The parts of a conversation here, `width` wide.
fn parts(ctx: &Ctx, talk: &ConversationSpace, width: usize) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let row = |name: String, value: String| {
        led(ctx, vec![Span::styled(name, look.text(Role::Text))], Span::styled(value, look.text(Role::Muted)), width)
    };
    let mut rows = vec![
        row(words.data_part_records().to_string(), text::size(talk.parts.records)),
        row(words.data_kind_output().to_string(), text::size(talk.parts.command_output)),
    ];
    let host = words.data_part_host(&words.agent(talk.agent.as_str()));
    match &talk.parts.host {
        HostRecord::None => {}
        HostRecord::Kept { bytes, .. } => rows.push(row(host, text::size(*bytes))),
        HostRecord::GoneByClaude { days, .. } => rows.push(row(host, words.data_host_gone(*days))),
        HostRecord::Missing { .. } => rows.push(row(host, words.data_host_missing().to_string())),
    }
    let mut notes = Vec::new();
    if let HostRecord::Kept { days: Some(days), .. } = &talk.parts.host {
        notes.push((words.data_keeps(*days), Role::Faint));
    }
    if talk.group == Group::Elsewhere
        && let Some(machine) = &talk.lives_on
    {
        notes.push((words.data_lives_on(machine.as_str()), Role::Faint));
    }
    if let Some(held) = &talk.held {
        notes.push((held.clone(), Role::Caution));
    }
    for (note, role) in notes {
        rows.extend(text::wrap_plain(&note, look.text(role), width).into_iter().map(Row::new));
    }
    rows
}

/// What the sheet beside the list says of a conversation.
fn sheet_of(ctx: &Ctx, talk: &ConversationSpace, width: usize) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let title = talk.title.clone().unwrap_or_else(|| words.data_untitled().to_string());
    let mut rows: Vec<Row> =
        text::wrap_plain(&title, look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD), width)
            .into_iter()
            .map(Row::new)
            .collect();
    rows.push(Row::blank());
    let fact =
        |name: &str, value: String| crate::pages::field(ctx, name, vec![Span::styled(value, look.text(Role::Muted))]);
    rows.push(fact(words.data_agent(), words.agent(talk.agent.as_str())));
    rows.push(fact(words.data_project(), talk.town.as_ref().map(ToString::to_string).unwrap_or_else(|| "—".into())));
    if let Some(at) = talk.last_activity {
        rows.push(fact(words.data_last(), words.ago(at, ctx.now)));
    }
    rows.push(Row::blank());
    rows.extend(parts(ctx, talk, width));
    rows
}

/// A kind of what is kept, as a share of all of it: its name, a bar and
/// how much.
fn kind_row(ctx: &Ctx, name: &str, column: usize, bytes: u64, total: u64, cells: usize) -> Row {
    let look = &ctx.look;
    let pad = column.saturating_sub(text::width(name));
    let mut spans = vec![Span::styled(format!("{name}{}", " ".repeat(pad)), look.text(Role::Text))];
    spans.extend(crate::kit::bar::bar(ctx, bytes as f64 / total.max(1) as f64, cells));
    spans.push(Span::styled(format!("  {}", text::size(bytes)), look.text(Role::Muted)));
    Row::new(Line::from(spans))
}

impl View for DataPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![listing(false), listing(true)]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Listed { fresh, space: Ok(space) } => {
                if fresh {
                    self.measuring = false;
                    self.failed = None;
                }
                // What was kept never takes the place of a newer measure.
                if let Some(space) = space
                    && (fresh || self.space.as_ref().is_none_or(|shown| space.at > shown.at))
                {
                    let names: BTreeSet<String> = space.conversations.iter().map(|talk| talk.name.clone()).collect();
                    self.ticked.retain(|name| names.contains(name));
                    self.open.retain(|name| names.contains(name));
                    self.space = Some(space);
                }
            }
            Came::Listed { fresh, space: Err(why) } => {
                if fresh {
                    self.measuring = false;
                    self.failed = Some(why);
                }
            }
            Came::Days(Ok((days, retention))) => {
                if let Some(space) = &mut self.space {
                    space.output_days = days;
                    space.output_retention = retention;
                }
            }
            Came::Days(Err(why)) | Came::Cleared(Err(why)) => {
                self.said = Some((crate::problem::said(&ctx.words, &why), true))
            }
            Came::Cleared(Ok(bytes)) => {
                self.said = Some((words.data_cleared(&text::size(bytes)), false));
                self.measuring = true;
                return Act::Ask(listing(true));
            }
            Came::Deleted(Ok(deletions)) => {
                self.over = None;
                self.ticked.clear();
                self.said = Some(self.deleted(ctx, &deletions));
                self.measuring = true;
                return Act::Ask(listing(true));
            }
            Came::Deleted(Err(why)) => match &mut self.over {
                Some(Over::Delete(_, confirm)) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                _ => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(over) = &mut self.over {
            match over {
                Over::Days(menu) => match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(days) => {
                        self.over = None;
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Days(match world.data(DataCall::OutputDays { days: Some(days) }).await {
                                Ok(DataReply::OutputDays { days, output_retention }) => Ok((days, output_retention)),
                                Ok(other) => Err(format!("{other:?}")),
                                Err(error) => Err(error.to_string()),
                            })
                        }));
                    }
                },
                Over::Delete(names, confirm) => match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let names = names.clone();
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Deleted(match world.data(DataCall::Delete { names }).await {
                                Ok(DataReply::Deleted { deletions }) => Ok(deletions),
                                Ok(other) => Err(format!("{other:?}")),
                                Err(error) => Err(error.to_string()),
                            })
                        }));
                    }
                },
            }
            return Act::Stay;
        }
        let spots = self.spots();
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        let spot = spots.get(self.list.selected).cloned();
        match key.code {
            KeyCode::Esc if !self.ticked.is_empty() => {
                self.ticked.clear();
                Act::Stay
            }
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char(' ') => {
                if let Some(Spot::Talk(name)) = spot {
                    match self.talk(&name).and_then(|talk| talk.held.clone()) {
                        Some(held) => self.said = Some((text::first_line(&held), true)),
                        None => {
                            if !self.ticked.remove(&name) {
                                self.ticked.insert(name);
                            }
                        }
                    }
                    self.list.selected = (self.list.selected + 1).min(spots.len().saturating_sub(1));
                }
                Act::Stay
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                let names = self.picked();
                if !names.is_empty() {
                    self.delete(ctx, names);
                }
                Act::Stay
            }
            KeyCode::Enter => match spot {
                Some(Spot::Output) => {
                    let now = self.space.as_ref().map(|space| space.output_days);
                    let items = OUTPUT_DAYS.iter().map(|days| Item::new(words.data_days(*days), *days)).collect();
                    let menu = Menu::new(words.data_output_said(), items).on(|days| Some(*days) == now);
                    self.over = Some(Over::Days(menu));
                    Act::Stay
                }
                Some(Spot::Cache) => Act::Ask(Ask::new(|world| async move {
                    Came::Cleared(match world.data(DataCall::ClearCache).await {
                        Ok(DataReply::CacheCleared { bytes }) => Ok(bytes),
                        Ok(other) => Err(format!("{other:?}")),
                        Err(error) => Err(error.to_string()),
                    })
                })),
                Some(Spot::Talk(name)) => {
                    if !self.open.remove(&name) {
                        self.open.insert(name);
                    }
                    Act::Stay
                }
                None => Act::Stay,
            },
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
        let item = |spot: &Spot| spots.iter().position(|one| one == spot);
        let mut rows = Vec::new();
        paint::open_section(&mut rows, paint::section(words.data_space(), look));
        match &self.space {
            Some(space) => {
                let all = total(space);
                rows.push(Row::new(Line::from(crate::pages::title(ctx, words.data_total(&text::size(all))))));
                if self.measuring {
                    rows.push(Row::new(quiet(ctx, words.data_refreshing(&words.ago(space.at, ctx.now)))));
                } else if let Some(why) = &self.failed {
                    rows.push(Row::new(wrong(ctx, words.data_failed())));
                    rows.push(Row::new(quiet(ctx, text::first_line(why))));
                }
                if let Some(unread) = &space.unread {
                    rows.push(Row::new(quiet(ctx, words.data_unread(unread.entries))));
                }
                rows.push(Row::blank());
                let kinds = &space.kinds;
                let shares = [
                    (words.data_kind_talks(), kinds.conversations + kinds.host_records),
                    (words.data_kind_output(), kinds.command_output),
                    (words.data_kind_cache(), kinds.cache),
                    (words.data_kind_program(), kinds.program),
                    (words.data_kind_other(), kinds.other),
                ];
                let column = shares.iter().map(|(name, _)| text::width(name)).max().unwrap_or(0) + 2;
                let cells = width.saturating_sub(column + 12).clamp(6, 32);
                for (name, bytes) in shares.into_iter().filter(|(_, bytes)| *bytes > 0) {
                    rows.push(kind_row(ctx, name, column, bytes, all, cells));
                }
                paint::open_section(&mut rows, paint::section(words.data_output(), look));
                match item(&Spot::Output) {
                    Some(at) => rows.push(
                        led(
                            ctx,
                            vec![Span::styled(words.data_output_said(), look.text(Role::Text))],
                            Span::styled(words.data_days(space.output_days), look.text(Role::Muted)),
                            width,
                        )
                        .item(at),
                    ),
                    None => rows.extend(
                        text::wrap_plain(words.data_output_unlimited(), look.text(Role::Faint), width)
                            .into_iter()
                            .map(Row::new),
                    ),
                }
                paint::open_section(&mut rows, paint::section(words.data_cache(), look));
                if let Some(at) = item(&Spot::Cache) {
                    rows.push(
                        led(
                            ctx,
                            vec![Span::styled(words.data_clear(), look.text(Role::Text))],
                            Span::styled(text::size(kinds.cache), look.text(Role::Muted)),
                            width,
                        )
                        .item(at),
                    );
                }
                rows.extend(
                    text::wrap_plain(words.data_cache_said(), look.text(Role::Faint), width).into_iter().map(Row::new),
                );
                let mut head = paint::section(words.data_kind_talks(), look);
                if !self.ticked.is_empty() {
                    let freed: u64 = space
                        .conversations
                        .iter()
                        .filter(|talk| self.ticked.contains(&talk.name))
                        .map(|talk| talk.bytes)
                        .sum();
                    let sum = words.data_delete_sum(self.ticked.len(), &text::size(freed));
                    head = head.right(Line::from(Span::styled(sum, look.text(Role::Accent))));
                }
                paint::open_section(&mut rows, head);
                let listed = talks(space);
                if listed.is_empty() {
                    rows.push(Row::new(quiet(ctx, words.data_none())));
                }
                let ticking = !self.ticked.is_empty();
                let mut group = None;
                for talk in listed {
                    if group != Some(talk.group) {
                        group = Some(talk.group);
                        let count = space.conversations.iter().filter(|one| one.group == talk.group).count();
                        if rows.last().is_some_and(|row: &Row| row.item.is_some()) {
                            rows.push(Row::blank());
                        }
                        rows.push(Row::new(Line::from(vec![
                            Span::styled(words.data_group(talk.group), look.text(Role::Muted)),
                            Span::styled(format!("  {count}"), look.text(Role::Faint)),
                        ])));
                    }
                    let Some(at) = item(&Spot::Talk(talk.name.clone())) else { continue };
                    let ticked = self.ticked.contains(&talk.name);
                    let mark = match (ticking, ticked) {
                        (false, _) => "",
                        (true, true) => "• ",
                        (true, false) => "◦ ",
                    };
                    let title = talk.title.clone().unwrap_or_else(|| words.data_untitled().to_string());
                    let mut tail: Vec<String> = Vec::new();
                    if let Some(town) = &talk.town {
                        tail.push(town.to_string());
                    }
                    if let Some(last) = talk.last_activity {
                        tail.push(words.data_ago(last, ctx.now));
                    }
                    let tail = if tail.is_empty() { String::new() } else { format!("  {}", tail.join(" · ")) };
                    let held = if talk.held.is_some() { format!("  {}", words.data_held()) } else { String::new() };
                    let size = text::size(talk.bytes);
                    // The title has the room first; what is said after it,
                    // what is left.
                    let line_room =
                        width.saturating_sub(text::width(mark) + text::width(&held) + text::width(&size) + 3);
                    let fitted =
                        text::fit(&title, line_room.saturating_sub(text::width(&tail).min(line_room / 2)).max(8));
                    let tail = text::fit(&tail, line_room.saturating_sub(text::width(&fitted)));
                    let left = Line::from(vec![
                        Span::styled(mark.to_string(), look.text(if ticked { Role::Accent } else { Role::Faint })),
                        Span::styled(fitted, look.text(if talk.held.is_some() { Role::Faint } else { Role::Text })),
                        Span::styled(tail, look.text(Role::Faint)),
                        Span::styled(held, look.text(Role::Caution)),
                    ]);
                    rows.push(Row::new(left).right(Line::from(Span::styled(size, look.text(Role::Muted)))).item(at));
                    if room.is_none() && self.open.contains(&talk.name) {
                        let shown = parts(ctx, talk, width.saturating_sub(4));
                        for row in shown {
                            let mut line = row.left;
                            line.spans.insert(0, Span::raw("    "));
                            rows.push(Row { left: line, ..row });
                        }
                    }
                }
            }
            None => match &self.failed {
                Some(why) => {
                    rows.push(Row::new(wrong(ctx, words.data_failed())));
                    rows.push(Row::new(quiet(ctx, text::first_line(why))));
                }
                None => rows.push(Row::new(quiet(ctx, words.data_reading()))),
            },
        }
        let spot = spots.get(self.list.selected);
        let beside = match (spot, room) {
            (Some(Spot::Talk(name)), Some(room)) => {
                self.talk(name).map(|talk| sheet_of(ctx, talk, room)).unwrap_or_default()
            }
            (Some(Spot::Output), Some(room)) => text::wrap_plain(words.data_output_said(), look.text(Role::Text), room)
                .into_iter()
                .map(Row::new)
                .collect(),
            (Some(Spot::Cache), Some(room)) => text::wrap_plain(words.data_cache_said(), look.text(Role::Text), room)
                .into_iter()
                .map(Row::new)
                .collect(),
            _ => Vec::new(),
        };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        match spot {
            Some(Spot::Talk(_)) => {
                keys.push(("Space", words.data_key_tick()));
                keys.push(("d", words.data_delete_go()));
                if room.is_none() {
                    keys.push(("Enter", words.data_key_open()));
                }
            }
            Some(Spot::Output) => keys.push(("Enter", words.kit_change())),
            Some(Spot::Cache) => keys.push(("Enter", words.data_clear())),
            None => {}
        }
        keys.push(("Esc", words.kit_back()));
        let mut crumbs = self.crumbs.clone();
        crumbs.push(words.here_data().to_string());
        let right = match &self.space {
            Some(space) => Line::from(Span::styled(space.machine.to_string(), look.text(Role::Muted))),
            None => Line::default(),
        };
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        match &mut self.over {
            Some(Over::Days(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Delete(_, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
