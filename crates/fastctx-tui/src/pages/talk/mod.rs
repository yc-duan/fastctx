//! Talking to one agent on any machine: what came before in its session,
//! then everything as it happens, and a place to type below it. Words typed
//! here go in as the user's; the agent can be told to stop its turn.

mod asks;
mod attach;
pub(crate) use attach::file_named;
mod beside;
mod browse;
mod find;
mod goal;
mod mention;
mod menu;
mod model;
mod queue;
mod record;
mod shared;
mod slash;
mod usage;
mod words;

use std::collections::VecDeque;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::logins::idle::IdleChoice;
use fastctx_types::residents::{Activity, Landed, Origin};
use fastctx_types::session::control::{Control, ControlState};
use fastctx_types::session::{Happened, SessionChange};
use fastctx_types::town::ResidentNow;
use fastctx_types::{Address, MachineName, TownName};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};

use super::{Page, quiet, wrong};
use crate::app::{Act, Around, Ctx, Data, Done, Feed, Job};
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::paint;
use crate::transcript::Transcript;
use crate::{text, who};

/// The most rows the place to type grows to, as a share of the screen.
const EDITOR_SHARE: u16 = 3;
/// The widest a conversation is laid out.
const MEASURE: u16 = 100;

pub struct TalkPage {
    address: Address,
    agent: String,
    origin: Option<Origin>,
    model: Option<String>,
    project: Option<String>,
    town: Option<TownName>,
    /// What it started that still runs and the colleagues it asked for,
    /// wherever they are.
    around: Result<Around, String>,
    /// The colleague picked among them, while the keys go to that list
    /// rather than to the place to type. Known by who it is: the list is
    /// asked for again and again, and its order changes as they work.
    picked: Option<Address>,
    /// What its host last reported it doing, and since when.
    state: Option<(Activity, Timestamp)>,
    waiting_for_user: bool,
    delivery_issues: Vec<fastctx_types::session::Undelivered>,
    /// The World started it, and brings its host back itself: words to it
    /// never wait for its next call of a World tool.
    held_by_world: bool,
    transcript: Transcript,
    editor: Editor,
    /// The first row shown, when the view is not following the end.
    top: Option<usize>,
    watching: Watching,
    round: u32,
    /// What became of the latest ask to stop.
    stopping: bool,
    note: Option<Line<'static>>,
    /// The machine this TUI runs on, when known: words sent are said there.
    here: Option<MachineName>,
    /// Words sent and not answered yet, oldest first; the World answers
    /// each send in turn.
    pending: VecDeque<u64>,
    /// The conversation's length and the rows it had, as last drawn, and
    /// the width it was laid out for.
    last_total: usize,
    last_height: usize,
    last_width: usize,
    /// Each item as last drawn: the row it begins at, the rows it takes,
    /// and whether the first of them is a blank line.
    laid: Vec<(usize, usize, bool)>,
    /// The item the caret is on, while the conversation is read back
    /// (`browse`); none while the keys go to the place to type.
    cursor: Option<usize>,
    /// A turn that ended while watched, to tell the user of when the
    /// terminal is not in front: a title and a line.
    notice: Option<(String, String)>,
    /// What lies over the page: its menu, or what a choice of it asks.
    over: Option<menu::Over>,
    /// Out of the list, everything of it kept.
    archived: bool,
    /// How it is compacted once idle, as set for it alone.
    idle: IdleChoice,
    /// A thread of its host's own that the user brought in.
    native: bool,
    /// It was deleted from here: what is said where words were typed.
    gone: Option<String>,
    /// The telling of the World last taken (`follow_world`).
    world_seen: usize,
    /// What the conversation offers: its commands, its models, the
    /// controls it takes; none until its node first answers.
    offers: Option<fastctx_types::session::control::Offers>,
    offers_asked: Option<std::time::Instant>,
    /// The list under `/`.
    slash: slash::Slash,
    /// What its host asks the user, oldest first, until each is answered.
    asks: Vec<asks::Asked>,
    /// Its input as its node keeps it for every device.
    shared: shared::Shared,
    /// The queued message being changed in the place to type.
    editing: Option<queue::Editing>,
    /// The thing chosen in the line of what waits, while it has the keys.
    queue_at: Option<usize>,
    /// The commands asked of it, by their ids, as last told.
    controls: std::collections::HashMap<String, fastctx_types::session::control::PendingControl>,
    /// The files listed under `@`.
    mention: mention::Mention,
    /// Its goal as last told, where it is followed.
    goal: Option<Box<fastctx_types::goals::View>>,
    /// What stands beside the conversation where the screen has room, and
    /// whether it had room when last drawn.
    beside: beside::Beside,
    summary: crate::plan_brief::history::Cards,
    last_summary: Vec<(usize, usize)>,
    wide: bool,
    /// The words looked for in it.
    find: find::Finding,
    /// What its host counted of each request it made.
    steps: usage::Steps,
}

enum Watching {
    Starting,
    Live,
    /// Broken and being opened again: why, and since when.
    Interrupted(String, std::time::SystemTime),
    Ended(Option<String>),
}

impl TalkPage {
    pub fn new(resident: ResidentNow, project: Option<String>, here: Option<MachineName>) -> Self {
        let address = fastctx_client::town::address(&resident);
        let agent = resident.about.host.agent.to_string();
        let state = resident.now.as_ref().map(|now| (now.activity, now.since));
        let mut page = Self::bare(address, agent, project, here);
        page.view_kept();
        page.town = resident.town.clone();
        page.origin = Some(resident.about.origin.clone());
        page.model = resident.about.model.clone();
        page.state = state;
        page.waiting_for_user = resident.now.as_ref().is_some_and(|now| now.waiting_for_user);
        page.held_by_world = resident.about.world_started;
        page.native = resident.about.native_resumed;
        page.archived = resident.removed.is_some();
        page.idle = resident.about.idle_compaction;
        page
    }

    /// A session just opened with the user's first words.
    pub fn opened(
        agent: String,
        town: Option<TownName>,
        project: Option<String>,
        first: String,
        said: fastctx_client::Said,
        here: MachineName,
    ) -> Self {
        let mut page = Self::bare(said.to.clone(), agent, project, Some(here.clone()));
        page.view_kept();
        page.town = town;
        page.origin = Some(Origin::User);
        page.held_by_world = true;
        let local = page.transcript.sending(first, Some(here));
        if page.stands(&said.landed) {
            page.transcript.landed(local, said.landed, said.to.machine);
        }
        page
    }

    /// The view the conversation was last read in on this computer: every
    /// step, unless only what was said was asked for.
    fn view_kept(&mut self) {
        if crate::chosen::said_only(&format!("{}@{}", self.address.resident, self.address.machine)) {
            self.transcript.set_said_only(true);
        }
    }

    /// Whether what the World said of words sent stands under them. Words a
    /// conversation the World started waits on its host for, with no reason
    /// given, stay on their way while the World brings the host back.
    fn stands(&self, landed: &Landed) -> bool {
        !(self.held_by_world && matches!(landed, Landed::Waiting { why: None, .. }))
    }

    fn bare(address: Address, agent: String, project: Option<String>, here: Option<MachineName>) -> Self {
        Self {
            transcript: Transcript::new(here.clone()),
            address,
            agent,
            origin: None,
            model: None,
            project,
            town: None,
            around: Ok(Around::default()),
            picked: None,
            state: None,
            waiting_for_user: false,
            delivery_issues: Vec::new(),
            held_by_world: false,
            editor: Editor::multi(),
            top: None,
            watching: Watching::Starting,
            round: 0,
            stopping: false,
            note: None,
            here,
            pending: VecDeque::new(),
            last_total: 0,
            last_height: 0,
            last_width: 0,
            laid: Vec::new(),
            cursor: None,
            notice: None,
            over: None,
            archived: false,
            idle: IdleChoice::default(),
            native: false,
            gone: None,
            world_seen: 0,
            offers: None,
            offers_asked: None,
            slash: slash::Slash::default(),
            asks: Vec::new(),
            shared: shared::Shared::default(),
            editing: None,
            queue_at: None,
            controls: std::collections::HashMap::new(),
            mention: mention::Mention::default(),
            goal: None,
            beside: beside::Beside::default(),
            summary: Default::default(),
            last_summary: Vec::new(),
            wide: false,
            find: find::Finding::default(),
            steps: usage::Steps::default(),
        }
    }

    /// The page closes: what was typed is written to the shared draft, and
    /// the search of its files let go.
    pub fn left(&mut self) -> Vec<crate::view::Ask> {
        self.leave_draft().into_iter().chain(self.mention_close()).collect()
    }

    /// The conversation at `address`, known by no more than where it is:
    /// one just made, as a fork is.
    pub(crate) fn at(
        address: Address,
        agent: String,
        town: Option<TownName>,
        project: Option<String>,
        here: Option<MachineName>,
    ) -> Self {
        let mut page = Self::bare(address, agent, project, here);
        page.town = town;
        page.origin = Some(Origin::User);
        page
    }

    /// What it asks of the World as it opens.
    pub fn start(&mut self) -> Vec<crate::view::Ask> {
        vec![self.ask_offers()]
    }

    /// Takes what the World last told of the conversation, once for each
    /// telling: its project, whether it is archived, how it compacts once
    /// idle. What was just done here stands until the World tells again.
    fn follow_world(&mut self, ctx: &Ctx) {
        let Some(world) = &ctx.world else { return };
        let told = std::sync::Arc::as_ptr(world) as usize;
        if std::mem::replace(&mut self.world_seen, told) == told {
            return;
        }
        let Some(resident) = who::standing(ctx, &self.address) else { return };
        if resident.town != self.town {
            self.town = resident.town.clone();
            self.project = self.town.as_ref().and_then(|town| menu::project_name(ctx, town));
        }
        self.archived = resident.removed.is_some();
        self.idle = resident.about.idle_compaction;
        if resident.about.model.is_some() {
            self.model = resident.about.model.clone();
        }
    }

    pub fn feed(&self) -> Option<Feed> {
        match self.watching {
            Watching::Ended(_) => None,
            _ => Some(Feed::Watch {
                resident: self.address.resident.clone(),
                machine: self.address.machine.clone(),
                town: self.town.clone(),
                round: self.round,
            }),
        }
    }

    pub fn animating(&self) -> bool {
        self.transcript.moving()
            || (matches!(self.state, Some((Activity::Busy, _))) && !self.waiting_for_user)
            || self
                .around
                .as_ref()
                .is_ok_and(|around| !around.jobs.is_empty() || around.colleagues.iter().any(fastctx_client::town::busy))
    }

    pub fn paste(&mut self, ctx: &Ctx, text: String) -> Act {
        if self.over.is_some() {
            self.over_paste(&text);
            return Act::Stay;
        }
        if self.finding() {
            self.find_paste(&text);
            return Act::Stay;
        }
        if self.gone.is_some() || self.cursor.is_some() {
            return Act::Stay;
        }
        self.picked = None;
        self.queue_at = None;
        // A file's path pasted whole is offered as an attachment.
        if self.editing.is_none() && self.pasted_file(ctx, &text) {
            return Act::Stay;
        }
        self.editor.insert(&text);
        self.typed();
        Act::Stay
    }

    /// What to tell the user of a turn that ended, once.
    pub fn take_notice(&mut self) -> Option<(String, String)> {
        self.notice.take()
    }

    pub fn data(&mut self, ctx: &Ctx, data: Data) -> Act {
        match data {
            Data::Got(got) => {
                let got = match got.downcast::<Vec<fastctx_types::session::Undelivered>>() {
                    Ok(pending) => {
                        self.delivery_issues = *pending;
                        return Act::Stay;
                    }
                    Err(other) => other,
                };
                let got = match got.downcast::<menu::Came>() {
                    Ok(came) => return self.came(ctx, *came),
                    Err(got) => got,
                };
                let got = match got.downcast::<slash::Came>() {
                    Ok(came) => return self.slash_came(ctx, *came),
                    Err(got) => got,
                };
                let got = match got.downcast::<asks::Answered>() {
                    Ok(answered) => return self.answered(ctx, *answered),
                    Err(got) => got,
                };
                let got = match got.downcast::<shared::Came>() {
                    Ok(came) => return self.shared_came(ctx, *came),
                    Err(got) => got,
                };
                let got = match got.downcast::<queue::Came>() {
                    Ok(came) => return self.queue_came(ctx, *came),
                    Err(got) => got,
                };
                let got = match got.downcast::<attach::Attached>() {
                    Ok(attached) => return self.attached(ctx, *attached),
                    Err(got) => got,
                };
                let got = match got.downcast::<mention::Came>() {
                    Ok(came) => return self.mention_came(*came),
                    Err(got) => got,
                };
                let got = match got.downcast::<beside::Came>() {
                    Ok(came) => {
                        self.beside_came(*came);
                        return Act::Stay;
                    }
                    Err(got) => got,
                };
                match got.downcast::<goal::Told>() {
                    Ok(told) => self.goal_told(*told),
                    Err(got) => {
                        if self.gone.is_none()
                            && let Ok(update) = got.downcast::<crate::plan_brief::history::Update>()
                        {
                            self.summary.apply(ctx, &self.address, *update);
                        }
                    }
                }
                return Act::Stay;
            }
            Data::History(events) => {
                self.watching = Watching::Live;
                self.steps.clear();
                for event in &events {
                    self.follow_state(&event.happened, event.at);
                    self.steps.event(event);
                }
                self.transcript.history(events);
            }
            Data::Event(event) => {
                self.follow_state(&event.happened, event.at);
                self.steps.event(&event);
                // The turn's end says how the stop came out; the note
                // that it was asked for has done its work.
                if let Happened::TurnEnded { .. } = event.happened
                    && std::mem::take(&mut self.stopping)
                {
                    self.note = None;
                }
                if let Happened::TurnEnded { end, .. } = &event.happened {
                    self.notice = Some((who::name(ctx, &self.agent, &self.address.machine), ended_line(ctx, end)));
                }
                // Its host lists other commands now: asked for when next needed.
                if matches!(&event.happened, Happened::Changed { change: SessionChange::CommandsChanged, .. }) {
                    self.offers_asked = None;
                }
                // What its host asks the user, and what was answered.
                match &event.happened {
                    Happened::Changed { turn, change: SessionChange::Request { id, request, params } } => {
                        self.asked(ctx, id, turn.as_deref(), request, params);
                    }
                    Happened::Changed { change: SessionChange::Resolved { id, .. }, .. } => self.resolved(ctx, id),
                    _ => {}
                }
                // A compaction asked for is done: its line is in the host's
                // record, read again where it did not come by itself.
                let told = match &event.happened {
                    Happened::Changed { change: SessionChange::Metadata { metadata }, .. } => {
                        crate::transcript::commands::told(metadata)
                    }
                    _ => None,
                };
                if let Some(control) = &told {
                    self.control_told(control.clone());
                }
                let compacted =
                    told.filter(|row| matches!(row.control, Control::Compact) && row.state == ControlState::Completed);
                self.transcript.event(event);
                if compacted.is_some_and(|row| self.transcript.compaction_unshown(&row.id)) {
                    self.round += 1;
                }
            }
            Data::Unwatched(why) => self.watching = Watching::Ended(why),
            Data::Interrupted { why, since } => self.watching = Watching::Interrupted(why, since),
            Data::Current => {
                if matches!(self.watching, Watching::Interrupted(..)) {
                    self.watching = Watching::Live;
                }
            }
            Data::Returned(Ok(Some(0))) => {}
            Data::Returned(Ok(code)) => self.note = Some(quiet(ctx, ctx.words.attach_exited(code))),
            Data::Returned(Err(why)) => {
                self.note = Some(wrong(ctx, ctx.words.attach_failed(&crate::problem::said(&ctx.words, &why))));
            }
            Data::Around(around) => {
                self.around = around;
                // One who is gone from the list leaves the pick at the first.
                if self.picked.is_some() && self.picked_index().is_none() {
                    self.picked = self.colleagues().first().map(fastctx_client::town::address);
                }
            }
            Data::Done { job, result } => match (job, result) {
                (Job::Talk { local, .. }, Ok(Done::Said(said, sent))) => {
                    // The outcome of the words it is of: sends end in any
                    // order, a long one's upload slower than a short one.
                    if let Some(at) = self.pending.iter().position(|pending| *pending == local) {
                        self.pending.remove(at);
                        // Gone as an attachment, the words shown are the line
                        // that went with it, as the conversation tells them.
                        self.transcript.resaid(local, sent, said.delivery.clone());
                        if self.stands(&said.landed) {
                            self.transcript.landed(local, said.landed, said.to.machine);
                        }
                    }
                }
                (Job::Talk { text, local, .. }, Ok(Done::Refused(_))) => {
                    if let Some(at) = self.pending.iter().position(|pending| *pending == local) {
                        self.pending.remove(at);
                        self.transcript.failed(local);
                    }
                    // Refused for certain, not sent: the words come back to be
                    // sent again, where nothing else is being typed.
                    if self.editor.is_empty() {
                        self.editor.set(&text);
                    }
                }
                (Job::Talk { local, .. }, Err(error)) => {
                    if let Some(at) = self.pending.iter().position(|pending| *pending == local) {
                        self.pending.remove(at);
                        if error.is_unconfirmed() {
                            self.transcript.landed(
                                local,
                                Landed::Uncertain { why: error.to_string() },
                                self.address.machine.clone(),
                            );
                        } else {
                            self.transcript.failed(local);
                        }
                    }
                }
                (Job::Stop { .. }, Ok(Done::Stopped(false))) => {
                    self.stopping = false;
                    self.note = Some(quiet(ctx, ctx.words.no_turn_running()));
                }
                (Job::Stop { .. }, Ok(_)) => {}
                (Job::Stop { .. }, Err(error)) => {
                    self.stopping = false;
                    let why =
                        if error.is_unconfirmed() { ctx.words.stop_unconfirmed() } else { ctx.words.not_stopped() };
                    self.note = Some(wrong(ctx, why.to_string()));
                }
                (Job::Attach { .. }, Ok(Done::Attachable(command))) => return Act::HandOver(command),
                (Job::Attach { .. }, Err(why)) => {
                    self.note =
                        Some(wrong(ctx, ctx.words.attach_failed(&crate::problem::said(&ctx.words, &why.to_string()))));
                }
                _ => {}
            },
            _ => {}
        }
        Act::Stay
    }

    /// The session's state as its events tell it.
    fn follow_state(&mut self, happened: &Happened, at: Timestamp) {
        match happened {
            Happened::TurnStarted { .. } => {
                self.state = Some((Activity::Busy, at));
                self.waiting_for_user = false;
                // A new turn makes an old note stale, and the turn at work
                // shows where the note was; a stop asked for still shows.
                if !self.stopping {
                    self.note = None;
                }
            }
            Happened::TurnEnded { .. } => {
                self.state = Some((Activity::Idle, at));
                self.waiting_for_user = false;
            }
            Happened::Changed { change: SessionChange::Status { waiting_for_user: Some(waiting), .. }, .. } => {
                self.waiting_for_user = *waiting;
            }
            _ => {}
        }
    }

    fn colleagues(&self) -> &[ResidentNow] {
        self.around.as_ref().map(|around| around.colleagues.as_slice()).unwrap_or_default()
    }

    /// Where the picked colleague sits in the list as it is now.
    fn picked_index(&self) -> Option<usize> {
        let picked = self.picked.as_ref()?;
        self.colleagues().iter().position(|colleague| fastctx_client::town::address(colleague) == *picked)
    }

    /// Keys while a colleague is picked: the arrows move among them, Enter
    /// goes to the one picked, and Tab or Esc returns to the place to type.
    /// Anything else is typing, and goes there too.
    fn pick_key(&mut self, key: &KeyEvent) -> Option<Act> {
        let count = self.colleagues().len();
        let index = self.picked_index().unwrap_or(0);
        let pick = |index: usize| self.colleagues().get(index).map(fastctx_client::town::address);
        match key.code {
            KeyCode::Up => self.picked = pick(index.saturating_sub(1)),
            KeyCode::Down => self.picked = pick((index + 1).min(count.saturating_sub(1))),
            KeyCode::Enter => {
                let colleague = self.colleagues().get(index)?.clone();
                self.picked = None;
                let page = TalkPage::new(colleague, self.project.clone(), self.here.clone());
                return Some(Act::Push(Page::Talk(Box::new(page))));
            }
            KeyCode::Tab | KeyCode::Esc => self.picked = None,
            _ => {
                self.picked = None;
                return None;
            }
        }
        Some(Act::Stay)
    }

    pub fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        self.follow_world(ctx);
        if self.over.is_some() {
            return self.over_key(ctx, &key);
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        // Words being typed to look for have the keys.
        if self.finding() {
            return self.find_key(ctx, &key);
        }
        // Deleted, it is read back and left: nothing more is said to it.
        if self.gone.is_some() && self.cursor.is_none() {
            match key.code {
                KeyCode::Esc => return Act::Back,
                KeyCode::Up | KeyCode::PageUp => self.browse_from_end(),
                _ => {}
            }
            return Act::Stay;
        }
        if self.picked.is_some()
            && let Some(act) = self.pick_key(&key)
        {
            return act;
        }
        // The caret on an item has the keys, but for those that stop a
        // turn or show every tool's details.
        let global = control && matches!(key.code, KeyCode::Char('x' | 'o' | 't' | 'r'));
        if self.cursor.is_some() && !global {
            return self.browse_key(ctx, &key);
        }
        // The line of what waits has the keys while a thing in it is chosen.
        if self.queue_at.is_some() && !control {
            return self.queue_key(ctx, &key);
        }
        // In a queued draft the send shortcut saves, but never dispatches.
        if self.editing.is_some() {
            if key.code == KeyCode::Esc {
                return self.queue_edit_end(ctx, false);
            }
            return if self.editor.message_key(&key) == Edit::Enter {
                self.queue_edit_end(ctx, true)
            } else {
                Act::Stay
            };
        }
        let newline = key.code == KeyCode::Enter && crate::chosen::modified_send();
        // The list under `/` has the keys that choose from it.
        if !control
            && !newline
            && let Some(listed) = self.listed(ctx)
            && let Some(act) = self.slash_key(ctx, &key, &listed)
        {
            return act;
        }
        // So has the list of files under `@`.
        if !control
            && !newline
            && self.mention_open()
            && let Some(act) = self.mention_key(&key)
        {
            return act;
        }
        // The picture on the clipboard goes with the words.
        if crate::kit::clipboard::asks_picture(&key) {
            return self.attach_clipboard(ctx);
        }
        match key.code {
            KeyCode::Esc => return Act::Back,
            // What the host asks comes before anything else Tab leads to.
            KeyCode::Tab if !self.asks.is_empty() => {
                self.open_first_ask(ctx);
                return Act::Stay;
            }
            // Then what waits in its line, then the colleagues it asked.
            KeyCode::Tab if !self.waiting().is_empty() => {
                self.queue_at = Some(0);
                return Act::Stay;
            }
            KeyCode::Tab if !self.colleagues().is_empty() => {
                self.picked = self.colleagues().first().map(fastctx_client::town::address);
                return Act::Stay;
            }
            KeyCode::Char('x') if control => return self.stop(ctx),
            KeyCode::Char('o') if control => {
                self.transcript.toggle_details();
                return Act::Stay;
            }
            KeyCode::Char('t') if control => return self.attach(ctx),
            KeyCode::Char('r') if control => {
                if matches!(self.watching, Watching::Ended(_)) {
                    self.round += 1;
                    self.watching = Watching::Starting;
                }
                return Act::Stay;
            }
            KeyCode::PageUp => {
                self.scroll_by(-1);
                return Act::Stay;
            }
            KeyCode::PageDown => {
                self.scroll_by(1);
                return Act::Stay;
            }
            KeyCode::Home if control => {
                self.top = Some(0);
                return Act::Stay;
            }
            KeyCode::End if control => {
                self.top = None;
                return Act::Stay;
            }
            _ => {}
        }
        let ready = !self.editor.is_empty() || (self.shared_on() && self.has_attachments());
        match self.editor.message_key(&key) {
            Edit::Enter if ready && self.archived => {
                self.note = Some(quiet(ctx, ctx.words.talk_archived_note()));
                Act::Stay
            }
            Edit::Enter if self.shared_on() && self.sending_files() => {
                self.note = Some(quiet(
                    ctx,
                    ctx.words.pick(
                        "请等附件上传完成，或移除未上传的文件",
                        "Wait for attachments or remove unfinished uploads.",
                    ),
                ));
                Act::Stay
            }
            Edit::Enter if ready => {
                let text = self.editor.text().to_string();
                // Words that begin with a command's name are the command.
                if let Some((name, args)) = slash::typed(text.trim()) {
                    return self.run_typed(ctx, &name, args);
                }
                self.editor.clear();
                self.note = None;
                self.say(text)
            }
            // A `/` begun asks what the conversation offers, where that is
            // not fresh.
            Edit::Changed if self.editor.text() == "/" => match self.offers_anew() {
                Some(ask) => Act::Ask(ask),
                None => Act::Stay,
            },
            Edit::Changed => {
                self.typed();
                // A name begun after `@` asks for the files that answer it.
                self.mention_typed().map_or(Act::Stay, Act::Ask)
            }
            Edit::Unhandled => {
                match key.code {
                    // With nothing being typed above, the up arrow reads
                    // back through the conversation, a caret on its items.
                    KeyCode::Up => self.browse_from_end(),
                    KeyCode::Down => self.scroll_lines(3),
                    _ => {}
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    /// Says `text` to the conversation: shown as on its way at once.
    /// Through its node's line where that is followed, so that words said
    /// while it works wait their turn there.
    fn say(&mut self, text: String) -> Act {
        if self.shared_on() {
            return self.send_shared(text);
        }
        self.top = None;
        let local = self.transcript.sending(text.clone(), self.here.clone());
        self.pending.push_back(local);
        Act::Do(Job::Talk { to: self.address.resident.clone(), machine: self.address.machine.clone(), text, local })
    }

    /// Hands the terminal to its host's own interface, which is reached on
    /// the machine it lives on.
    fn attach(&mut self, ctx: &Ctx) -> Act {
        if self.here.as_ref() != Some(&self.address.machine) {
            self.note = Some(quiet(ctx, ctx.words.attach_elsewhere(self.address.machine.as_str())));
            return Act::Stay;
        }
        Act::Do(Job::Attach { resident: self.address.resident.clone() })
    }

    /// Pages of scrolling; a page here is the last body height drawn.
    fn scroll_by(&mut self, pages: i64) {
        self.scroll_lines(pages * self.last_height.max(4) as i64 - pages.signum() * 2);
    }

    fn scroll_lines(&mut self, lines: i64) {
        let bottom = self.last_total.saturating_sub(self.last_height);
        let top = self.top.unwrap_or(bottom) as i64 + lines;
        let top = top.clamp(0, bottom as i64) as usize;
        self.top = if top >= bottom { None } else { Some(top) };
    }

    /// A row for each colleague it asked for, then for each thing it
    /// started that still runs: who or what, then how it stands.
    fn around_rows(&self, ctx: &Ctx) -> Vec<paint::Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let around = match &self.around {
            Ok(around) => around,
            Err(why) => return vec![paint::Row::new(quiet(ctx, words.running_unseen(&text::first_line(why))))],
        };
        let mut rows = Vec::new();
        for (item, colleague) in around.colleagues.iter().enumerate() {
            let mut left = vec![
                who::mark(ctx, colleague),
                Span::raw("  "),
                Span::styled(who::resident_name(ctx, colleague), look.text(Role::Text)),
            ];
            if let Origin::Colleague { label, .. } = &colleague.about.origin {
                left.push(Span::styled(format!("  {}", words.quoted(label)), look.text(Role::Muted)));
            }
            let state = match colleague.now.as_ref().map(|now| (now.activity, now.since)) {
                _ if !colleague.here => words.left().to_string(),
                Some((Activity::Busy, _)) if colleague.now.as_ref().is_some_and(|now| now.waiting_for_user) => {
                    words.waiting_for_user().to_string()
                }
                Some((Activity::Busy, since)) => format!("{} {}", words.busy(), words.since(since, ctx.now)),
                Some((Activity::Idle, since)) => format!("{} {}", words.idle(), words.since(since, ctx.now)),
                Some((Activity::Asleep, _)) => words.asleep().to_string(),
                None => String::new(),
            };
            rows.push(
                paint::Row::new(Line::from(left))
                    .right(Line::from(Span::styled(state, look.text(Role::Faint))))
                    .item(item),
            );
        }
        for job in &around.jobs {
            let left = Line::from(vec![
                Span::styled("◦  ", look.faded(Role::Alive, ctx.breath)),
                Span::styled(text::first_line(&job.command), look.text(Role::Muted)),
            ]);
            let right = Line::from(Span::styled(
                format!("{} · {}", job.machine, words.since(job.started_at, ctx.now)),
                look.text(Role::Faint),
            ));
            rows.push(paint::Row::new(left).right(right));
        }
        rows
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect, pasting: Option<usize>) {
        self.follow_world(ctx);
        let words = &ctx.words;
        let look = &ctx.look;
        // The conversation keeps two cells clear at each side and grows no
        // wider than a line is still comfortable to read. The dot of a step
        // stands on its left edge; everything read begins two cells in.
        let mut pane =
            Rect { x: area.x + 2, y: area.y, width: area.width.saturating_sub(4).min(MEASURE), height: area.height };
        let mut sheet = beside::room(area, pane);
        let right = sheet.map_or(pane.right(), Rect::right);
        let inset = area.right().saturating_sub(right + 2) / 2;
        pane.x += inset;
        if let Some(side) = &mut sheet {
            side.x += inset;
        }
        let edge = pane.x + 2;
        let inner = pane.width.saturating_sub(2);
        let width = pane.width as usize;
        self.wide = sheet.is_some();
        if let Some(sheet) = sheet {
            self.draw_beside(ctx, frame.buffer_mut(), sheet);
        }
        let buffer = frame.buffer_mut();
        let layout = text::Layout::default();
        let bottom = pane.y + pane.height.saturating_sub(1);

        // The head: the way back, what the conversation is called and
        // where it is; on the right, how the session stands.
        let named = who::name(ctx, &self.agent, &self.address.machine);
        let mut about: Vec<String> = self.project.iter().cloned().collect();
        let title = match self.transcript.title() {
            Some(title) => {
                about.push(named);
                title.to_string()
            }
            None => named,
        };
        if let Some(Origin::Colleague { asked_by, label }) = &self.origin {
            about.push(format!("{}{}", words.asked_by(&who::address_name(ctx, asked_by)), words.quoted(label)));
        }
        let head = Line::from(vec![
            Span::styled("‹ ", look.text(Role::Accent)),
            Span::styled(title, look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD)),
            Span::styled(format!("   {}", about.join(" · ")), look.text(Role::Faint)),
        ]);
        // A turn at work shows above the place to type, where the eye is.
        let mut state = match self.state {
            Some((Activity::Idle, since)) => quiet(ctx, format!("{} {}", words.idle(), words.since(since, ctx.now))),
            Some((Activity::Asleep, _)) => quiet(ctx, words.asleep().to_string()),
            _ => Line::default(),
        };
        if self.archived && self.gone.is_none() {
            state = quiet(ctx, words.talk_archived().to_string());
        }
        paint::line(buffer, pane.x, pane.y, pane.width, &head, &state, false, look);

        // The place to type, at the bottom: a block on a raised ground,
        // half a row of it above and below; the words behind `›`, and under
        // them the model on the left and how full the context is on the
        // right. The keys stand a row under it.
        let footer = Rect { x: edge, y: bottom, width: inner, height: 1 };
        let typing_width = (pane.width as usize).saturating_sub(4);
        let (mut lines, caret) = self.editor.layout(typing_width, look.text(Role::Text));
        let empty = self.editor.text().is_empty();
        if empty && self.gone.is_none() {
            lines = vec![Line::from(Span::styled(words.say_to(&words.agent(&self.agent)), look.text(Role::Faint)))];
        }
        let most = (pane.height / EDITOR_SHARE).max(1) as usize;
        let first_shown = (caret.0 + 1).saturating_sub(most);
        let shown = lines.len().min(most);
        let box_bottom = bottom.saturating_sub(2);
        let foot = box_bottom.saturating_sub(1);
        let words_top = foot.saturating_sub(shown as u16);
        let box_top = words_top.saturating_sub(1);
        let block = Rect { x: pane.x, y: words_top, width: pane.width, height: shown as u16 + 1 };
        if let Some(ground) = look.color(Role::Raised) {
            let half = look.text(Role::Ground).fg(ground);
            layout.write_line(
                buffer,
                Rect::new(pane.x, box_top, pane.width, 1),
                &Line::styled("▄".repeat(width), half),
            );
            layout.write_line(
                buffer,
                Rect::new(pane.x, box_bottom, pane.width, 1),
                &Line::styled("▀".repeat(width), half),
            );
            paint::fill(buffer, block, look.on(Role::Text, Role::Raised));
        }
        layout.write_line(buffer, Rect::new(pane.x, words_top, 1, 1), &Line::styled("›", look.text(Role::Accent)));
        for (row, line) in lines.iter().skip(first_shown).take(shown).enumerate() {
            paint::line(buffer, edge, words_top + row as u16, typing_width as u16, line, &Line::default(), false, look);
        }
        let model = Line::from(Span::styled(self.model_said(ctx), look.text(Role::Muted)));
        let context = match self.transcript.context() {
            Some((used, Some(window))) if window > 0 => {
                let part = used as f64 / window as f64;
                let mut spans = vec![];
                if inner >= 66 {
                    spans.push(Span::styled(format!("{}  ", words.context()), look.text(Role::Faint)));
                }
                if inner >= 40 {
                    spans.extend(crate::kit::bar::bar(ctx, part, 10));
                }
                spans.push(Span::styled(format!("  {}%", used.saturating_mul(100) / window), look.text(Role::Muted)));
                Line::from(spans)
            }
            Some((used, window)) => quiet(ctx, words.context_used(used, window)),
            None => Line::default(),
        };
        paint::line(buffer, edge, foot, typing_width as u16, &model, &context, false, look);
        paint::reground(buffer, block, look, Role::Raised);
        paint::lift_rules(buffer, block, look);

        // Above the box, what is going on: a note, or the turn at work.
        let status = Rect { x: edge, y: box_top.saturating_sub(1), width: inner, height: 1 };
        let finding = self.find_line(ctx);
        let status_line = if let Some((line, _)) = &finding {
            Some(line.clone())
        } else if let Some(count) = pasting.filter(|_| self.over.is_none()) {
            Some(quiet(ctx, words.pasting(count)))
        } else if let Some(gone) = &self.gone {
            Some(quiet(ctx, gone.clone()))
        } else if let Watching::Ended(why) = &self.watching {
            Some(match why {
                Some(why) => wrong(ctx, words.watch_broke(&text::first_line(why))),
                None => quiet(ctx, words.watch_ended()),
            })
        } else if let Watching::Interrupted(why, since) = &self.watching {
            let lasted = since.elapsed().map(|lasted| lasted.as_secs()).unwrap_or_default();
            Some(wrong(ctx, words.watch_interrupted(&words.duration(lasted), &text::first_line(why))))
        } else if self.note.is_some() {
            self.note.clone()
        } else if let Some(asked) = self.ask_line(ctx) {
            Some(asked)
        } else if let Some(issue) = self.delivery_issues.first() {
            let count = self.delivery_issues.len();
            let first = issue.job.as_ref().map(|(machine, job)| format!("{job}@{machine}")).unwrap_or_default();
            let what = words.pick("条远端通知未送达", "pending delivery issues");
            Some(Line::from(Span::styled(format!("{count} {what}  {first}"), look.text(Role::Caution))))
        } else if self.archived {
            Some(quiet(ctx, words.talk_archived_note()))
        } else if self.waiting_for_user {
            Some(quiet(ctx, words.waiting_for_user()))
        } else if let Some((Activity::Busy, since)) = self.state {
            // The dot of a turn at work breathes where the dots of its
            // steps stand.
            layout.write_line(
                buffer,
                Rect::new(pane.x, status.y, 1, 1),
                &Line::styled(crate::transcript::DOT, look.faded(Role::Text, ctx.breath)),
            );
            let mut spans =
                vec![Span::styled(format!("{} {}", words.busy(), words.since(since, ctx.now)), look.text(Role::Muted))];
            if !self.stopping {
                spans.push(Span::styled(format!("   Ctrl+X {}", words.key_stop()), look.text(Role::Faint)));
            }
            Some(Line::from(spans))
        } else {
            None
        };
        if let Some(line) = status_line {
            paint::line(buffer, status.x, status.y, status.width, &line, &Line::default(), false, look);
        }

        // Its colleagues and what it started that still runs, above that,
        // in at most half the room left for the conversation.
        // Its goal comes first, then what waits in its line, then those it
        // works with.
        let goal_row = self.goal_row(ctx);
        let mut around = self.queue_rows(ctx);
        let waits = self.waiting().len();
        let mut picked = self.queue_at.map(|at| at.min(waits.saturating_sub(1)));
        let colleagues = self.around_rows(ctx);
        if picked.is_none() {
            picked = self.picked_index().map(|index| waits + index);
        }
        around.extend(colleagues.into_iter().map(|mut row| {
            row.item = row.item.map(|item| waits + item);
            row
        }));
        let mut room = (status.y.saturating_sub(pane.y + 3) / 2).max(1) as usize;
        // The goal's line takes a row of that room for itself.
        let listing = self.listed(ctx).is_some() || self.mention_open();
        let goal_row = goal_row.filter(|_| room > 1 && !listing);
        room -= usize::from(goal_row.is_some());
        // The files attached to the words, last, where the eye goes.
        if let Some(attached) = self.attached_line(ctx) {
            around.push(paint::Row::new(attached));
        }
        // The commands under `/` take that room while they are listed, and
        // the files under `@`.
        if let Some(listed) = self.listed(ctx) {
            (around, picked) = self.slash_rows(ctx, &listed);
        } else if self.mention_open() {
            (around, picked) = self.mention_rows(ctx);
        }
        if around.len() > room {
            // Rows keep the colleague they belong to, so the pick still
            // finds its row after the list is cut.
            let shown = room - 1;
            let first = picked.map_or(0, |picked| (picked + 1).saturating_sub(shown));
            let hidden = around.len() - shown;
            around = around.into_iter().skip(first).take(shown).collect();
            around.push(paint::Row::new(quiet(ctx, words.more_rows(hidden))));
        }
        if let Some(row) = goal_row {
            around.insert(0, row);
        }
        let around_top = status.y.saturating_sub(around.len() as u16);
        let around_area = Rect { x: edge, y: around_top, width: inner, height: around.len() as u16 };
        paint::rows(buffer, around_area, &around, 0, picked, look);
        let above = around_top;

        // The conversation, above that, a row clear under it.
        let body = Rect { x: pane.x, y: pane.y + 2, width: pane.width, height: above.saturating_sub(pane.y + 3) };
        self.draw_record(ctx, buffer, body);

        // The keys.
        let (send, newline) = crate::chosen::message_keys();
        let keys = if self.queue_at.is_some() {
            self.queue_keys(ctx)
        } else if self.editing.is_some() {
            vec![(send, words.kit_save()), (newline, words.key_newline()), ("Esc", words.kit_cancel())]
        } else if self.picked.is_some() {
            vec![("Enter", words.key_open_colleague()), ("↑↓", words.key_choose()), ("Esc", words.key_back_to_typing())]
        } else if self.cursor.is_some() {
            self.browse_keys(ctx)
        } else if self.gone.is_some() {
            vec![("↑", words.key_read_back()), ("Ctrl+K", words.key_more()), ("Esc", words.key_back())]
        } else {
            let mut keys = vec![(send, words.key_send()), (newline, words.key_newline()), ("↑", words.key_read_back())];
            if empty && !self.colleagues().is_empty() {
                keys.push(("Tab", words.key_colleagues()));
            }
            if self.transcript.has_tools() {
                keys.push(("Ctrl+O", words.key_details(self.transcript.details())));
            }
            if matches!(self.watching, Watching::Ended(_)) {
                keys.push(("Ctrl+R", words.key_watch_again()));
            }
            keys.push(("/", words.key_commands()));
            keys.push(("Ctrl+K", words.key_more()));
            keys.push(("Esc", words.key_back()));
            keys
        };
        paint::footer(buffer, footer, look, &keys);

        if self.over.is_some() {
            self.draw_over(ctx, frame, area, pasting);
        } else if let Some((_, caret)) = finding {
            frame.set_cursor_position(Position::new(status.x + caret as u16, status.y));
        } else if !empty && self.picked.is_none() && self.cursor.is_none() && self.gone.is_none() {
            let row = caret.0.saturating_sub(first_shown) as u16;
            frame.set_cursor_position(Position::new(edge + caret.1 as u16, words_top + row));
        }
    }
}

/// A turn's end in a line: its last message's first line, or how it ended
/// when it did not complete.
fn ended_line(ctx: &Ctx, end: &fastctx_types::session::TurnEnd) -> String {
    use fastctx_types::session::TurnHow;
    let words = &ctx.words;
    let reason = end.reason.as_deref().map(text::first_line);
    match &end.how {
        TurnHow::Completed => {
            end.last_message.as_deref().map(text::first_line).unwrap_or_else(|| words.turn_done().to_string())
        }
        TurnHow::Interrupted if reason.is_none() => words.turn_stopped().to_string(),
        TurnHow::Interrupted => words.turn_interrupted(reason.as_deref()),
        TurnHow::Failed => words.turn_failed(reason.as_deref()),
        TurnHow::Other(how) => words.turn_ended_as(how),
    }
}
