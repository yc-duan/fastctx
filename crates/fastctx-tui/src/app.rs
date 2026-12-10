//! The TUI's state: a stack of pages, the top one on the screen. A page
//! answers keys with what should happen next; work for the World runs
//! beside the screen, and its answer comes back to the page that asked,
//! wherever that page is in the stack by then.

use std::sync::Arc;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::{Said, TownRecord, TownView};
use fastctx_types::calls::HostCommand;
use fastctx_types::project::{MapView, RecordFields, TownSummary};
use fastctx_types::session::SessionEvent;
use fastctx_types::town::{ResidentNow, RunningJob};
use fastctx_types::world::{NodesReply, WorldNow};
use fastctx_types::{AccountName, AgentName, HubName, MachineName, ResidentId, TownName};
use jiff::Timestamp;
use ratatui::Frame;

use crate::design::Look;
use crate::input::Input;
use crate::over::Over;
use crate::pages::Page;
use crate::places::Place;
use crate::sessions::{Report, Status};
use crate::view::{Ask, Got, Sub};
use crate::words::Words;

/// What every page draws with.
#[derive(Clone)]
pub struct Ctx {
    pub look: Look,
    pub words: Words,
    pub now: Timestamp,
    /// How far a mark of something happening has faded, 0 to 1: it
    /// breathes while something is busy.
    pub breath: f32,
    /// Tenths of a second since the screen opened: what turns, turns by it.
    pub frame: u64,
    /// Whether this computer's interfaces talk to agents, shared with its
    /// graphical interface: off until the node says otherwise.
    pub conversations: bool,
    /// The World as this computer's node holds it, told again as it
    /// changes: none until it first answers.
    pub world: Option<Arc<WorldNow>>,
}

/// What a page wants after a key or an answer.
pub enum Act {
    Stay,
    Push(Page),
    /// This page gives way to another, as a form does to what it made.
    Replace(Page),
    Back,
    Quit,
    Do(Job),
    /// This terminal goes to an agent's own program until it exits; the
    /// page hears how it went (`Data::Returned`).
    HandOver(HostCommand),
    /// Work for the World, whose answer comes back to this page
    /// (`Data::Got`).
    Ask(Ask),
    /// Several of these, in order.
    All(Vec<Act>),
    /// Another of the places at the top of the interface takes the screen:
    /// the pages opened from the one shown close.
    Place(Place),
    /// The interface is drawn in this look from now on, as this computer's
    /// settings chose it.
    Look(Look),
    /// The interface speaks this language from now on.
    Words(Words),
    /// The interface closes, and the program that ran it does this.
    Finish(crate::then::Then),
}

/// Something done beside the screen for a page.
#[derive(Debug)]
pub enum Work {
    Job(Box<Job>),
    Ask(Ask),
}

/// Something to ask of the World for a page.
#[derive(Clone, Debug)]
pub enum Job {
    Talk {
        to: ResidentId,
        machine: MachineName,
        text: String,
        /// The words shown as sent from here, whose outcome this is.
        local: u64,
    },
    Stop {
        resident: ResidentId,
        machine: MachineName,
    },
    /// How to open a resident of this machine in its agent's own interface.
    Attach {
        resident: ResidentId,
    },
    Open {
        agent: AgentName,
        town: Option<TownName>,
        node: Option<MachineName>,
        text: String,
        choices: fastctx_types::agents::Choices,
    },
    OpenTown {
        town: TownName,
        fields: RecordFields,
    },
    EditTown {
        town: TownName,
        fields: RecordFields,
    },
    /// Logs this computer in to an account, at the hub `hub` as the user
    /// wrote it.
    Login {
        hub: String,
        account: AccountName,
        password: String,
        register: bool,
        name: Option<MachineName>,
    },
    /// The line that installs a Linux server and registers it as a machine
    /// of `account`, valid for `hours`.
    ServerLine {
        hub: HubName,
        account: AccountName,
        hours: u32,
    },
    /// What another computer logs in with: the hub's addresses and the
    /// account; it brings its own password.
    Device {
        hub: HubName,
        account: AccountName,
    },
    Logout {
        hub: HubName,
        account: AccountName,
    },
    /// Takes `name` out of `account`; `seen` also marks it shown, for
    /// 「不是我」.
    Remove {
        hub: HubName,
        account: AccountName,
        name: MachineName,
        reason: String,
        seen: bool,
    },
    /// The user saw that `name` came into `account`.
    Seen {
        hub: HubName,
        account: AccountName,
        name: MachineName,
    },
    /// The user saw that the networks said dissolved were.
    SeenDissolved,
    /// Put the World's tools into the user's own sessions on this machine;
    /// `raise` agrees to raising Codex's shared output limit.
    Apply {
        raise: bool,
    },
    /// Take them out again.
    Unapply,
    /// Turns the conversations in this computer's interfaces on or off.
    Conversations {
        on: bool,
    },
    /// Put the World's tools into one login of an agent on this machine,
    /// `machine`, or take them out.
    ApplyHome {
        host: crate::sessions::Host,
        home: std::path::PathBuf,
        into: bool,
        raise: bool,
        /// What the user changed of the World's tools is rewritten.
        take_back: bool,
        machine: MachineName,
    },
}

/// What the World answered a job.
#[derive(Debug)]
pub enum Done {
    /// Words said, and those that went: the line beside their attachment
    /// where they went as one (design §28.49).
    Said(Said, String),
    /// Words the node refused for certain, why: not sent, to be sent again.
    Refused(String),
    Stopped(bool),
    Attachable(HostCommand),
    /// A session opened, and its first words as they went: the line beside
    /// their attachment where they went as one (design §28.49).
    Opened(Said, String),
    Record(Box<TownRecord>),
    /// The line that installs a server, and until when it works.
    ServerLine {
        text: String,
        expires: Timestamp,
    },
    /// Where another computer logs in, and as which account.
    Device {
        addresses: Vec<String>,
        account: AccountName,
    },
    LoggedIn {
        hub: HubName,
        name: MachineName,
        account: AccountName,
        /// What came of keeping this machine connected afterwards.
        kept: Result<fastctx_install::service::Kept, String>,
    },
    Changed,
    Applied(Report),
    Unapplied(Report),
    /// Codex's shared output limit is lower than the World needs, and
    /// raising it was not yet agreed to.
    NeedsRaise {
        current: i64,
        requested: u64,
    },
}

/// What a page keeps up to date with while it is on top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feed {
    Town {
        town: TownName,
        all: bool,
    },
    Nodes,
    /// The machines and projects to choose from when opening a session.
    Choices,
    /// A watch of a session; `round` counts the times it was started, so
    /// asking again starts it anew.
    Watch {
        resident: ResidentId,
        machine: MachineName,
        /// Its town, whose machines say what it started that still runs;
        /// outside a town, every machine of the World says.
        town: Option<TownName>,
        round: u32,
    },
}

/// One login of an agent of another account assisting one of this
/// computer's, on a machine of that account's (`world-network.md`,
/// 共享机器与智能体协助).
#[derive(Clone, Debug)]
pub struct Assisting {
    pub machine: MachineName,
    pub agent: AgentName,
    /// The login's directory there; none for the agent's default login.
    pub home: Option<std::path::PathBuf>,
    /// Whose machine it is.
    pub owner: Option<AccountName>,
    /// The account it assists.
    pub to: fastctx_types::access::HubAccount,
}

/// Something that came back for a page.
#[derive(Debug)]
pub enum Data {
    Town {
        view: Result<TownView, String>,
        map: Result<Box<MapView>, String>,
    },
    Nodes(Result<NodesReply, String>),
    /// What this computer's accounts see of each hub: who came in and was
    /// not shown yet, and each account's level; and the networks it was on
    /// that were dissolved, not yet seen.
    Accounts(Vec<fastctx_types::accounts::HubAccounts>, Vec<fastctx_types::accounts::Dissolution>),
    Choices {
        nodes: Result<NodesReply, String>,
        towns: Result<Vec<TownSummary>, String>,
        /// The agents of other accounts assisting this computer's.
        assisting: Vec<Assisting>,
    },
    History(Vec<SessionEvent>),
    Event(SessionEvent),
    /// The watch could not open, with why.
    Unwatched(Option<String>),
    /// The watch broke, or opening it again failed, and it is being opened
    /// again: why, and since when.
    Interrupted {
        why: String,
        since: std::time::SystemTime,
    },
    /// The watch is current: first, or again after it broke.
    Current,
    /// What the agent being watched has going on besides its turns.
    Around(Result<Around, String>),
    /// Whether the user's own sessions here have the World's tools.
    Sessions(Result<Status, String>),
    Program(Result<fastctx_types::renewal::Status, String>),
    /// This computer's agents, a line for each of their logins.
    Agents(Result<fastctx_types::agents::AgentsReply, String>),
    /// What the World answered a job the page asked for.
    Done {
        job: Job,
        result: Result<Done, String>,
    },
    /// An agent's own program had the terminal and exited, with its exit
    /// code when it had one, or could not be started.
    Returned(Result<Option<i32>, String>),
    /// What a page of the newer kind asked for or follows (`crate::view`).
    Got(Got),
}

/// What an agent has going on besides its turns, wherever it is.
#[derive(Clone, Debug, Default)]
pub struct Around {
    /// What it started that still runs.
    pub jobs: Vec<RunningJob>,
    /// The colleagues it asked for.
    pub colleagues: Vec<ResidentNow>,
}

pub struct App {
    pub ctx: Ctx,
    pages: Vec<(u64, Page)>,
    next_id: u64,
    pub quit: bool,
    /// A program a page asked to hand the terminal to, and that page.
    handed: Option<(u64, HostCommand)>,
    started: Instant,
    /// A paste is arriving: this many characters so far.
    pasting: Option<usize>,
    /// Which of the places at the top the first page is.
    place: Place,
    /// What lies over the page shown: the palette, or a question the whole
    /// interface asks.
    over: Option<Over>,
    /// The look changed, and the terminal's ground is to follow.
    relooked: bool,
    /// What the program that ran the interface does once it closed.
    pub then: Option<crate::then::Then>,
    /// What came into the World's view that is told of, and what of it is
    /// still to be told.
    presence: crate::presence::Presence,
    told: Vec<(String, String)>,
}

impl App {
    pub fn new(look: Look, words: Words) -> Self {
        let ctx = Ctx { look, words, now: Timestamp::now(), breath: 0.0, frame: 0, conversations: false, world: None };
        let place = Place::World;
        let root = place.page(&ctx);
        Self {
            ctx,
            pages: vec![(0, root)],
            next_id: 1,
            quit: false,
            handed: None,
            started: Instant::now(),
            pasting: None,
            place,
            over: None,
            relooked: false,
            then: None,
            presence: crate::presence::Presence::default(),
            told: Vec::new(),
        }
    }

    /// What the first page asks of the World as the interface opens.
    pub fn begin(&mut self) -> Vec<(u64, Work)> {
        let ctx = self.ctx.clone();
        let (id, page) = self.top();
        page.starts(&ctx).into_iter().map(|work| (id, work)).collect()
    }

    /// Advances the clock and the breathing of busy marks.
    pub fn tick(&mut self) {
        self.ctx.now = Timestamp::now();
        // One breath every 2.4 seconds: slow enough to stay quiet.
        let phase = (self.started.elapsed().as_millis() % 2400) as f32 / 2400.0;
        self.ctx.breath = 0.55 * (0.5 - 0.5 * (phase * std::f32::consts::TAU).cos());
        self.ctx.frame = (self.started.elapsed().as_millis() / 100) as u64;
    }

    fn top(&mut self) -> (u64, &mut Page) {
        let (id, page) = self.pages.last_mut().expect("the first page is never left");
        (*id, page)
    }

    /// The interface's optional parts changed, here or in another of this
    /// computer's interfaces. Without conversations, the pages that belong
    /// to them close; what they started goes on.
    pub fn features(&mut self, features: fastctx_types::features::Features) {
        self.ctx.conversations = features.conversations;
        if !features.conversations {
            let mut first = true;
            self.pages.retain(|(_, page)| std::mem::take(&mut first) || !page.of_conversations());
        }
    }

    /// The World was told, at first or again as it changed.
    pub fn world(&mut self, world: Arc<WorldNow>) {
        let told = self.presence.look(&self.ctx.words, &world, self.ctx.now);
        self.told.extend(told);
        self.ctx.world = Some(world);
    }

    /// What the page on top keeps up to date with.
    pub fn feed(&self) -> Option<(u64, Feed)> {
        let (id, page) = self.pages.last().expect("the first page is never left");
        page.feed().map(|feed| (*id, feed))
    }

    /// What the pages of the newer kind follow, each with its page.
    pub fn subs(&self) -> Vec<(u64, Sub)> {
        let last = self.pages.len().saturating_sub(1);
        self.pages
            .iter()
            .enumerate()
            .flat_map(|(at, (id, page))| page.subs(&self.ctx, at == last).into_iter().map(|sub| (*id, sub)))
            .collect()
    }

    /// What to tell the user of: turns that ended in the conversations
    /// open, and what came into the World's view (`crate::presence`).
    pub fn notices(&mut self) -> Vec<(String, String)> {
        let mut notices: Vec<(String, String)> =
            self.pages.iter_mut().filter_map(|(_, page)| page.take_notice()).collect();
        notices.append(&mut self.told);
        notices
    }

    /// Whether anything on the screen is happening now, so it breathes.
    pub fn animating(&self) -> bool {
        self.pages.last().is_some_and(|(_, page)| page.animating()) || self.pasting.is_some()
    }

    pub fn input(&mut self, input: Input) -> Vec<(u64, Work)> {
        match input {
            Input::Key(key) => self.key(key),
            Input::Paste(text) => {
                self.pasting = None;
                if let Some(over) = &mut self.over {
                    over.paste(&text);
                    return Vec::new();
                }
                let ctx = self.ctx.clone();
                let (id, page) = self.top();
                let act = page.paste(&ctx, text);
                self.apply(id, act)
            }
            Input::Pasting(count) => {
                self.pasting = Some(count);
                Vec::new()
            }
            // A sequence no page reads, such as a terminal's answer nobody asked for.
            Input::Resize | Input::Sequence(_) | Input::Focus(_) => Vec::new(),
            Input::Failed(_) => {
                self.quit = true;
                Vec::new()
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Vec<(u64, Work)> {
        let ctx = self.ctx.clone();
        // Ctrl+C leaves from under the palette too; asked a second time
        // over the question it raised, it is the answer.
        if is_quit(&key) && matches!(self.over.take(), Some(Over::Leaving(_))) {
            self.quit = true;
            return Vec::new();
        }
        // What lies over the page has the keys.
        if let Some(over) = &mut self.over {
            let went = over.key(&ctx, &key);
            return self.went(went);
        }
        if is_quit(&key) {
            // Words written and not saved are not dropped by one key.
            if self.pages.iter().any(|(_, page)| page.unsaved()) {
                self.over = Some(Over::leaving(&ctx));
            } else {
                self.quit = true;
            }
            return Vec::new();
        }
        // The keys, from anywhere; asked again over its own page, it closes.
        if key.code == KeyCode::F(1) && !matches!(self.pages.last(), Some((_, page)) if page.is_help()) {
            let id = self.pages.last().map(|(id, _)| *id).unwrap_or(0);
            let help = crate::places::help::HelpPage::default();
            return self.apply(id, Act::Push(Page::View(Box::new(help))));
        }
        if key.code == KeyCode::Char('k') && key.modifiers == KeyModifiers::CONTROL {
            let here = self.pages.last().map(|(_, page)| page.menu(&ctx)).unwrap_or_default();
            self.over = Some(Over::palette(&ctx, self.place, here));
            return Vec::new();
        }
        // On the first page, where no words are being typed, Tab and the
        // digits lead to the other places.
        if self.pages.len() == 1
            && !self.pages[0].1.typing()
            && let Some(place) = Place::by_key(&ctx, self.place, &key)
        {
            return self.go(place);
        }
        let (id, page) = self.top();
        let act = page.key(&ctx, key);
        self.apply(id, act)
    }

    /// What came of a key given to what lies over the page.
    fn went(&mut self, went: crate::over::Went) -> Vec<(u64, Work)> {
        use crate::over::Went;
        match went {
            Went::Stay => Vec::new(),
            Went::Close => {
                self.over = None;
                Vec::new()
            }
            Went::Quit => {
                self.quit = true;
                Vec::new()
            }
            Went::Place(place) => {
                self.over = None;
                self.go(place)
            }
            Went::Open(page) => {
                self.over = None;
                let id = self.pages.last().map(|(id, _)| *id).unwrap_or(0);
                self.apply(id, Act::Push(*page))
            }
            Went::Here(chosen) => {
                self.over = None;
                let ctx = self.ctx.clone();
                let (id, page) = self.top();
                let act = page.chosen(&ctx, &chosen);
                self.apply(id, act)
            }
        }
    }

    /// Another place takes the screen: the first page becomes it, and what
    /// was opened from the one before closes.
    fn go(&mut self, place: Place) -> Vec<(u64, Work)> {
        if place == self.place && self.pages.len() == 1 {
            return Vec::new();
        }
        self.place = place;
        let mut page = place.page(&self.ctx);
        let id = self.next_id;
        self.next_id += 1;
        let mut works: Vec<(u64, Work)> = page.starts(&self.ctx).into_iter().map(|work| (id, work)).collect();
        for (_, closed) in std::mem::replace(&mut self.pages, vec![(id, page)]) {
            works.extend(self.closed(closed));
        }
        works
    }

    /// What a page leaves to be done as it closes, such as words typed on
    /// it written where they are kept: done though the page is gone, and
    /// its outcome told to no one.
    fn closed(&mut self, mut page: Page) -> Vec<(u64, Work)> {
        page.left(&self.ctx).into_iter().map(|ask| (u64::MAX, Work::Ask(ask))).collect()
    }

    /// What every page leaves to be done as the interface closes.
    pub fn leaving(&mut self) -> Vec<Ask> {
        let ctx = self.ctx.clone();
        self.pages.iter_mut().flat_map(|(_, page)| page.left(&ctx)).collect()
    }

    /// An answer for the page `id`; dropped when that page is gone.
    pub fn data(&mut self, id: u64, data: Data) -> Vec<(u64, Work)> {
        let ctx = self.ctx.clone();
        let Some(page) = self.pages.iter_mut().find(|(page_id, _)| *page_id == id).map(|(_, page)| page) else {
            return Vec::new();
        };
        let act = page.data(&ctx, data);
        self.apply(id, act)
    }

    /// An answer for the page on the screen, as a script makes one up.
    #[cfg(feature = "preview")]
    pub(crate) fn data_top(&mut self, data: Data) -> Vec<(u64, Work)> {
        let id = self.pages.last().map(|(id, _)| *id).unwrap_or(0);
        self.data(id, data)
    }

    fn apply(&mut self, id: u64, act: Act) -> Vec<(u64, Work)> {
        match act {
            Act::Stay => Vec::new(),
            Act::Push(mut page) => {
                let new = self.next_id;
                self.next_id += 1;
                let works = page.starts(&self.ctx);
                self.pages.push((new, page));
                works.into_iter().map(|work| (new, work)).collect()
            }
            Act::Replace(mut page) => {
                let Some(at) = self.pages.iter().position(|(page_id, _)| *page_id == id).filter(|at| *at > 0) else {
                    return Vec::new();
                };
                let new = self.next_id;
                self.next_id += 1;
                let mut works: Vec<(u64, Work)> = page.starts(&self.ctx).into_iter().map(|work| (new, work)).collect();
                let (_, closed) = std::mem::replace(&mut self.pages[at], (new, page));
                works.extend(self.closed(closed));
                works
            }
            Act::Back => {
                if self.pages.len() > 1 && self.pages.last().is_some_and(|(page_id, _)| *page_id == id) {
                    let mut works = match self.pages.pop() {
                        Some((_, closed)) => self.closed(closed),
                        None => Vec::new(),
                    };
                    // The page under it is on the screen again, and may
                    // read anew what was changed above it.
                    let ctx = self.ctx.clone();
                    let (under, page) = self.top();
                    works.extend(page.shown(&ctx).into_iter().map(|ask| (under, Work::Ask(ask))));
                    return works;
                }
                Vec::new()
            }
            Act::Quit => {
                self.quit = true;
                Vec::new()
            }
            Act::Do(job) => vec![(id, Work::Job(Box::new(job)))],
            Act::Ask(ask) => vec![(id, Work::Ask(ask))],
            Act::All(acts) => acts.into_iter().flat_map(|act| self.apply(id, act)).collect(),
            Act::Place(place) => self.go(place),
            Act::Look(look) => {
                self.ctx.look = look;
                self.relooked = true;
                Vec::new()
            }
            Act::Words(words) => {
                self.ctx.words = words;
                Vec::new()
            }
            Act::Finish(then) => {
                self.then = Some(then);
                self.quit = true;
                Vec::new()
            }
            Act::HandOver(command) => {
                self.handed = Some((id, command));
                Vec::new()
            }
        }
    }

    /// The program to hand the terminal to, and the page that asked.
    pub fn take_handed(&mut self) -> Option<(u64, HostCommand)> {
        self.handed.take()
    }

    /// The look, where it changed since last asked: the terminal's own
    /// ground follows it.
    pub fn take_relooked(&mut self) -> Option<Look> {
        std::mem::take(&mut self.relooked).then_some(self.ctx.look)
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let ctx = self.ctx.clone();
        let area = frame.area();
        let pasting = self.pasting;
        let (_, page) = self.top();
        page.draw(&ctx, frame, area, pasting);
        if let Some(over) = &mut self.over {
            over.draw(&ctx, frame, area);
        }
    }
}

/// Ctrl+C leaves from anywhere.
fn is_quit(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}
