//! Conversations and colleagues on any machine: those that go on,
//! the latest first, or those archived. `/` narrows them by their names,
//! ids, agents, machines and projects. `c` cycles through all, main chats
//! and colleagues. One is opened, archived or brought
//! back, deleted after being asked; the archived ones are deleted all at
//! once after being asked.

mod directory;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use directory::{Directory, Scope};
use fastctx_types::access::Written;
use fastctx_types::management::Management;
use fastctx_types::residents::{Activity, Origin};
use fastctx_types::town::ResidentNow;
use fastctx_types::{Address, TownName};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::narrow::Narrow;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, quiet, talk, wrong};
use crate::paint::Row;
use crate::view::{Ask, Got, View};
use crate::{text, who};

/// What came of something asked of the conversations.
enum Came {
    /// Archived or brought back.
    Managed(Result<(), String>),
    /// Deleted: how many were asked for, and the first that failed.
    Forgotten(usize, Option<String>),
}

enum Over {
    Delete(Confirm, Address),
    DeleteAll(Confirm, Vec<Address>, usize),
}

#[derive(Default)]
pub struct TalksPage {
    /// Whether the archived ones are listed, in place of those that go on.
    archived: bool,
    scope: Scope,
    directory: Directory,
    first: usize,
    selected: Option<Address>,
    narrow: Narrow,
    list: List,
    over: Option<Over>,
    /// Said at the foot: what was done, or what went wrong.
    said: Option<(String, bool)>,
}

/// When a conversation last did anything.
fn latest(resident: &ResidentNow) -> Timestamp {
    let acted = resident.last_action.as_ref().map(|action| action.at);
    let stood = resident.now.as_ref().map(|now| now.since);
    acted.into_iter().chain(stood).max().unwrap_or(resident.about.born_at)
}

/// What the sheet beside the list says of a conversation: its name, whose
/// agent and where, its project, how it stands and what it did last.
fn side(ctx: &Ctx, resident: &ResidentNow, project: Option<String>, width: usize) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let muted = |said: String| vec![Span::styled(said, look.text(Role::Muted))];
    let mut rows: Vec<Row> = text::wrap_plain(
        &who::talk_name(resident),
        look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD),
        width,
    )
    .into_iter()
    .map(Row::new)
    .collect();
    rows.push(Row::new(quiet(ctx, who::resident_name(ctx, resident))));
    rows.push(Row::blank());
    if let Some(project) = project {
        rows.push(crate::pages::field(ctx, words.data_project(), muted(project)));
    }
    let origin = match &resident.about.origin {
        Origin::User => words.opened_by_you().to_string(),
        Origin::Colleague { asked_by, label } => {
            format!("{}{}", words.asked_by(&who::address_name(ctx, asked_by)), words.quoted(label))
        }
    };
    rows.push(crate::pages::field(ctx, words.talks_side_origin(), muted(origin)));
    if let Some(source) = &resident.about.forked_from {
        rows.push(crate::pages::field(ctx, words.talks_side_forked(), muted(source.resident.to_string())));
    }
    rows.push(crate::pages::field(ctx, words.talks_side_born(), muted(words.ago(resident.about.born_at, ctx.now))));
    if let Some(model) = resident.about.model.as_ref().filter(|model| !model.is_empty()) {
        rows.push(crate::pages::field(ctx, words.model_title(), muted(model.clone())));
    }
    rows.push(crate::pages::field(ctx, words.talks_side_id(), muted(resident.about.id.to_string())));
    if let Some(now) = &resident.now {
        let since = words.since(now.since, ctx.now);
        let state = match now.activity {
            _ if resident.turn_queued => words.waiting_for_slot().to_string(),
            Activity::Busy if now.waiting_for_user => words.waiting_for_user().to_string(),
            Activity::Busy => format!("{} {since}", words.busy()),
            Activity::Idle => format!("{} {since}", words.idle()),
            Activity::Asleep => format!("{} {since}", words.asleep()),
        };
        rows.push(crate::pages::field(ctx, words.talks_side_state(), muted(state)));
    }
    if let Some(action) = &resident.last_action {
        rows.push(Row::blank());
        rows.push(Row::new(quiet(ctx, format!("{}  {}", words.talks_side_last(), words.ago(action.at, ctx.now)))));
        let said = format!("{} {} → {}", action.hand, text::first_line(&action.what), action.result);
        rows.extend(text::wrap_plain(&said, look.text(Role::Text), width).into_iter().map(Row::new));
    }
    rows
}

impl TalksPage {
    pub fn new() -> Self {
        Self::default()
    }

    fn project(ctx: &Ctx, town: Option<&TownName>) -> Option<String> {
        let world = ctx.world.as_ref()?;
        let town = town?;
        world.towns.iter().find(|one| one.town == *town).map(|one| one.record.name.clone())
    }

    fn refresh(&mut self, ctx: &Ctx) {
        let changed = self.directory.refresh(ctx, self.scope, self.archived, self.narrow.query());
        // At the top follow recent activity. Below it, a newly announced
        // batch should not put the keys on another conversation.
        if changed
            && self.list.selected != 0
            && let Some(was) = &self.selected
            && let Some(index) = (0..self.directory.len()).find(|&index| {
                self.directory
                    .get(ctx, index)
                    .is_some_and(|row| row.about.id == was.resident && row.about.machine == was.machine)
            })
        {
            self.list.selected = index;
        }
        self.list.clamp(self.directory.len());
    }

    fn under<'a>(&self, ctx: &'a Ctx) -> Option<&'a ResidentNow> {
        self.directory.get(ctx, self.list.selected)
    }

    fn all_archived(&self) -> bool {
        self.archived && self.scope == Scope::All && self.narrow.query().trim().is_empty()
    }

    fn manage(&mut self, ctx: &Ctx, resident: &ResidentNow, action: Management) -> Act {
        let address = fastctx_client::town::address(resident);
        self.said = Some((ctx.words.kit_working().to_string(), false));
        Act::Ask(Ask::new(move |world| async move {
            let machine = Written::from(&address.machine);
            Came::Managed(
                world.manage(address.resident, Some(machine), action).await.map(|_| ()).map_err(|e| e.to_string()),
            )
        }))
    }

    fn forget(addresses: Vec<Address>, asked: usize) -> Act {
        Act::Ask(Ask::new(move |world| async move {
            let mut failed = None;
            for address in addresses {
                let machine = Written::from(&address.machine);
                if let Err(error) = world.forget_conversation(address.resident, machine).await {
                    failed.get_or_insert(error.to_string());
                }
            }
            Came::Forgotten(asked, failed)
        }))
    }
}

impl View for TalksPage {
    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.narrow.typing() || self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Delete(confirm, _) | Over::DeleteAll(confirm, ..)) => confirm.paste(&pasted),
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
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Managed(Ok(())) => self.said = None,
            Came::Managed(Err(why)) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            Came::Forgotten(_, Some(why)) => match &mut self.over {
                Some(Over::Delete(confirm, _) | Over::DeleteAll(confirm, ..)) => {
                    confirm.failed(crate::problem::said(&ctx.words, &why))
                }
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
            Came::Forgotten(asked, None) => {
                self.over = None;
                self.said = Some((words.talks_deleted(asked), false));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Delete(confirm, address)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        return Self::forget(vec![address.clone()], 1);
                    }
                }
                return Act::Stay;
            }
            Some(Over::DeleteAll(confirm, addresses, asked)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        return Self::forget(addresses.clone(), *asked);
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
        self.refresh(ctx);
        if self.list.key(&key, self.directory.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Enter => match self.under(ctx) {
                Some(resident) => {
                    let project = Self::project(ctx, resident.town.as_ref());
                    let here = ctx.world.as_ref().map(|world| world.here.clone());
                    Act::Push(Page::Talk(Box::new(talk::TalkPage::new(resident.clone(), project, here))))
                }
                None => Act::Stay,
            },
            KeyCode::Char('q') => Act::Quit,
            KeyCode::Char('n') => Act::Push(Page::View(Box::new(super::new_talk::NewTalkPage::new(None)))),
            KeyCode::Char('c') => {
                self.scope = self.scope.next();
                self.list.selected = 0;
                Act::Stay
            }
            KeyCode::Char('a') => {
                self.archived = !self.archived;
                self.list.selected = 0;
                Act::Stay
            }
            KeyCode::Char('x') => match self.under(ctx) {
                Some(resident) if self.archived => self.manage(ctx, resident, Management::Restore),
                Some(resident) => self.manage(ctx, resident, Management::Archive),
                None => Act::Stay,
            },
            KeyCode::Char('d') => {
                if let Some(resident) = self.under(ctx) {
                    let address = fastctx_client::town::address(resident);
                    let mut what =
                        words.talk_delete_what(resident.about.host.agent.as_str(), who::asked(ctx, &address));
                    if resident.now.as_ref().is_some_and(|now| now.activity == Activity::Busy) {
                        what = format!("{what}\n{}", words.talk_delete_working());
                    }
                    let confirm =
                        Confirm::new(words.talk_delete_title(&who::talk_name(resident)), what, words.talk_delete())
                            .grave();
                    self.over = Some(Over::Delete(confirm, address));
                }
                Act::Stay
            }
            // Every archived conversation listed, at once: the word typed
            // says it is meant.
            KeyCode::Char('D') if self.all_archived() => {
                let selected: Vec<_> = (0..self.directory.len()).filter_map(|i| self.directory.get(ctx, i)).collect();
                if !selected.is_empty() {
                    let asked = selected.len();
                    let addresses = who::deletion_roots(&selected);
                    let confirm = Confirm::new(
                        words.talks_delete_all_title(asked),
                        words.talks_delete_all_what(),
                        words.talk_delete(),
                    )
                    .grave()
                    .typing(words.talk_delete());
                    self.over = Some(Over::DeleteAll(confirm, addresses, asked));
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        self.refresh(ctx);
        self.selected = self.under(ctx).map(fastctx_client::town::address);
        let total = self.directory.len();
        let margin = usize::from(area.height).max(1);
        let first = self.list.selected.saturating_sub(margin);
        let end = self.list.selected.saturating_add(margin + 1).min(total);
        self.list.shift_window(self.first, first);
        self.first = first;
        let talks: Vec<_> = (first..end).filter_map(|i| self.directory.get(ctx, i)).collect();
        let mut rows = self.narrow.rows(ctx);
        if ctx.world.is_none() {
            rows.push(Row::new(quiet(ctx, words.talks_reading())));
        } else if talks.is_empty() {
            let said = match (self.narrow.is_on() || self.scope != Scope::All, self.archived) {
                (true, _) => words.kit_none_found(),
                (false, true) => words.talks_none_archived(),
                (false, false) => words.talks_none(),
            };
            rows.push(Row::new(quiet(ctx, said)));
        }
        // The agent (with its machine where they are on more than one) and
        // how long ago go in columns of one width, so that the names line
        // up. The project is on the sheet beside, or after the name where
        // there is no sheet.
        let room = crate::pages::sheet_width(area);
        let agos: Vec<String> = talks.iter().map(|resident| words.ago(latest(resident), ctx.now)).collect();
        let ago_cells = agos.iter().map(|ago| text::width(ago)).max().unwrap_or(0);
        // What a name and the agents' column share: the row less its mark,
        // the gap before the right and the time.
        let shared = crate::pages::width_beside(area).saturating_sub(3 + 2 + ago_cells);
        let abouts = who::agent_column(ctx, &talks, shared);
        for (item, resident) in talks.iter().enumerate() {
            let mut left = vec![
                who::mark(ctx, resident),
                Span::raw("  "),
                Span::styled(who::talk_name(resident), look.text(Role::Text)),
            ];
            if room.is_none()
                && let Some(project) = Self::project(ctx, resident.town.as_ref())
            {
                left.push(Span::styled(format!("  {project}"), look.text(Role::Faint)));
            }
            let right = Line::from(vec![
                Span::styled(abouts[item].clone(), look.text(Role::Muted)),
                Span::styled(text::flush(&agos[item], ago_cells), look.text(Role::Faint)),
            ]);
            rows.push(Row::new(Line::from(left)).right(right).item(first + item));
        }
        let size = if self.archived { words.talks_archived(total) } else { words.talks_count(total) };
        let label = match self.scope {
            Scope::All => size,
            Scope::Main => format!("{} · {size}", words.pick("主会话", "Main")),
            Scope::Colleagues => format!("{} · {size}", words.key_colleagues()),
        };
        let count = Line::from(Span::styled(label, look.text(Role::Muted)));
        let mut keys = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            keys.push(("Enter", words.key_talk()));
            keys.push(("n", words.new_title()));
            keys.push(("/", words.key_narrow()));
            keys.push(("c", words.pick("切换来源", "filter origin")));
            keys.push(("a", if self.archived { words.talks_key_going() } else { words.talks_key_archived() }));
            keys.push(("x", if self.archived { words.talk_restore() } else { words.talk_archive() }));
            keys.push(("d", words.talk_delete()));
            if self.all_archived() {
                keys.push(("D", words.talks_key_delete_all()));
            }
        }
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        // The one the keys are on, beside the list where there is room.
        let beside = match (self.under(ctx), room) {
            (Some(resident), Some(room)) => side(ctx, resident, Self::project(ctx, resident.town.as_ref()), room),
            _ => Vec::new(),
        };
        let page = Sheet { place: Some(Place::Talks), crumbs: Vec::new(), right: count, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        self.narrow.caret(ctx, frame, area);
        match &mut self.over {
            Some(Over::Delete(confirm, _) | Over::DeleteAll(confirm, ..)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
