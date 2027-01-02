//! A session as a conversation: words said to the
//! agent, what it writes and what it shows of its thinking, the steps it
//! set out, each tool it uses with where and how it ended, how each turn
//! ended, and what its host said about the session. It reads the session's
//! events and nothing else; what it shows of words the user is sending
//! comes from what the World answered.
//!
//! What came before arrives as history and may repeat in what comes live;
//! the same words in the same turn and the same item are shown once.

pub mod commands;
pub mod ended;
mod last_words;
mod plan;
mod step;
pub mod told;
mod words;

pub(crate) use step::DOT;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;

use fastctx_types::MachineName;
use fastctx_types::residents::Landed;
use fastctx_types::session::control::{ControlState, PendingControl};
use fastctx_types::session::{
    Does, Happened, Health, HealthKind, Part, SessionChange, SessionEvent, Speaker, Step, StepStatus, Tool, ToolStatus,
    TurnEnd, TurnHow, What,
};
use jiff::Timestamp;
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::paint;
use crate::{markdown, text, who};

pub struct Transcript {
    items: Vec<Item>,
    next_local: u64,
    /// The machine this TUI runs on: the user's words typed here need no
    /// name above them.
    here: Option<MachineName>,
    /// How full the session's context is, as its host last said.
    context: Option<(u64, Option<u64>)>,
    title: Option<String>,
    /// Every tool's input and output shown under its row.
    details: bool,
    /// Only what was said is shown: the words that went in, the answers
    /// and the plans, and how a turn ended where it did not complete.
    said_only: bool,
    /// The tools shown so one by one, by their turn and item.
    open: HashSet<(String, String)>,
    /// Each item's lines as last laid out, beside it in `items`: an item
    /// that changed is laid out again, the rest are not.
    laid: RefCell<Vec<Option<Arc<Vec<Line<'static>>>>>>,
    /// The width, and the room the tools' names take, the lines kept were
    /// laid out for.
    laid_for: Cell<(usize, usize)>,
    /// The turn and name of every item that has them, to tell at once that
    /// one is new: a long conversation is not searched for each.
    known: HashSet<(String, String)>,
    /// What waits for the user's answer to what the host asked.
    waiting: Waiting,
}

/// A step that waits for the user's answer to what its host asked: the one
/// the host named, or else the last still going.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Waiting {
    #[default]
    No,
    Item(String),
    Last,
}

/// One item as it is drawn: its lines, and whether a blank line stands
/// before them.
pub struct Block {
    pub blank: bool,
    pub lines: Arc<Vec<Line<'static>>>,
}

/// What an item is, for what can be done with it where it is shown.
pub enum Seen<'a> {
    /// Words that went in; `sending`, while the World has not answered.
    Heard {
        text: &'a str,
        turn: Option<&'a str>,
        sending: bool,
        files: &'a [SentFile],
    },
    Generated {
        files: &'a [SentFile],
    },
    /// What the agent wrote in answer.
    Message {
        text: &'a str,
        turn: &'a str,
    },
    Thinking {
        text: &'a str,
    },
    Plan {
        text: &'a str,
    },
    Tool {
        tool: &'a Tool,
        turn: &'a str,
        open: bool,
    },
    Ended {
        turn: &'a str,
        end: &'a TurnEnd,
    },
    /// Something the user asked of the conversation; `open`, where what its
    /// host said of it is shown under it.
    Command {
        row: &'a PendingControl,
        open: bool,
    },
    /// Anything else: read, with nothing to do to it.
    Other,
}

/// A file that went with words: one the user sent, or a picture the host
/// kept of them.
#[derive(Clone, Debug)]
pub struct SentFile {
    pub name: String,
    pub size: Option<u64>,
    pub mime: Option<String>,
    pub source: fastctx_types::attachments::AttachmentSource,
}

impl SentFile {
    /// The files that went with `message`: those sent, then the pictures
    /// its host kept that no file sent stands for.
    fn of(message: &fastctx_types::session::UserMessage) -> Vec<Self> {
        let sent = message.attachments.iter().map(|attachment| Self {
            name: attachment.file.name.clone(),
            size: Some(attachment.file.size),
            mime: Some(attachment.file.media_type.clone()),
            source: attachment.clone().into(),
        });
        let kept = message.images.iter().enumerate().map(|(at, image)| Self {
            name: image.name.clone().unwrap_or_else(|| format!("image-{}", at + 1)),
            size: None,
            mime: image.media_type.clone(),
            source: image.source.clone(),
        });
        sent.chain(kept).collect()
    }
}

enum Item {
    Sound {
        files: Vec<SentFile>,
        missing: Vec<String>,
    },
    Heard {
        from: Option<Speaker>,
        text: String,
        turn: Option<String>,
        /// The words' delivery: the history's, or, of words sent from here,
        /// the one the World gave them once it answered.
        delivery: Option<fastctx_types::NoticeId>,
        sending: Option<Sending>,
        /// The files that went with the words.
        attached: Vec<SentFile>,
        /// When they were said, where that is known.
        at: Option<Timestamp>,
    },
    Prose {
        at: Timestamp,
        item: String,
        turn: String,
        kind: Prose,
        text: String,
        writing: bool,
        laid: Laid,
        /// Thinking: how long it took, where the host said.
        took: Option<u64>,
    },
    Tool {
        item: String,
        turn: String,
        tool: Box<Tool>,
        at: Timestamp,
        ended: Option<(Timestamp, Use)>,
    },
    Steps {
        turn: String,
        steps: Vec<Step>,
        note: Option<String>,
    },
    Compaction {
        item: String,
        turn: String,
    },
    /// Something the host reported that the World has no name for.
    Other {
        item: String,
        turn: String,
        kind: String,
    },
    /// What one of the agent's own sub-agents is doing, as its host says.
    Activity {
        at: Timestamp,
        item: String,
        turn: String,
        text: String,
    },
    Ended {
        turn: String,
        end: TurnEnd,
    },
    Health {
        health: Health,
        failed_turn: Option<String>,
    },
    /// Something the user asked of the conversation, as its node last told
    /// how it stands.
    Command {
        row: Box<PendingControl>,
    },
    Note {
        text: String,
        role: Role,
    },
    /// Words the World handed over without learning whether a turn took
    /// them.
    Uncertain,
}

/// What the agent writes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prose {
    Message,
    Thinking,
    Plan,
}

/// What the agent wrote, laid out for the width it was last drawn at:
/// its Markdown is read again only when the text or the width changes.
#[derive(Default)]
struct Laid {
    shown: RefCell<Option<(usize, Vec<Line<'static>>)>>,
    /// How its code was coloured, kept while the text grows.
    memo: RefCell<markdown::Memo>,
}

impl Laid {
    fn lines(&self, ctx: &Ctx, text: &str, width: usize) -> Vec<Line<'static>> {
        let mut shown = self.shown.borrow_mut();
        match &*shown {
            Some((at, lines)) if *at == width => lines.clone(),
            _ => {
                let lines = markdown::render_remembering(text, width, &ctx.look, &mut self.memo.borrow_mut());
                *shown = Some((width, lines.clone()));
                lines
            }
        }
    }

    /// The text changed: it is laid out again when next drawn.
    fn changed(&self) {
        self.shown.borrow_mut().take();
    }
}

/// Words the user is sending from here, until the session says it heard
/// them.
struct Sending {
    local: u64,
    state: SendState,
}

enum SendState {
    Going,
    Landed(Landed, MachineName),
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Done,
    Failed,
    /// Refused before it ran.
    Declined,
    /// Its turn ended before it did.
    Cut,
    Unknown,
}

/// Whether words sent as `said` under `sent` are those heard as `text`
/// under `heard`: by delivery where both tell one, else by the words.
fn same(
    said: &str,
    sent: Option<&fastctx_types::NoticeId>,
    text: &str,
    heard: Option<&fastctx_types::NoticeId>,
) -> bool {
    match (sent, heard) {
        (Some(sent), Some(heard)) => sent == heard,
        _ => said == text,
    }
}

impl Transcript {
    pub fn new(here: Option<MachineName>) -> Self {
        Self {
            items: Vec::new(),
            next_local: 0,
            here,
            context: None,
            title: None,
            details: false,
            said_only: false,
            open: HashSet::new(),
            laid: RefCell::new(Vec::new()),
            laid_for: Cell::new((0, 0)),
            known: HashSet::new(),
            waiting: Waiting::No,
        }
    }

    /// What waits for the user's answer now.
    pub fn set_waiting(&mut self, waiting: Waiting) {
        if self.waiting != waiting {
            self.waiting = waiting;
            self.changed();
        }
    }

    /// The turn and name of the step that waits, where one does.
    fn waiting_key(&self) -> Option<(&str, &str)> {
        fn running(item: &Item) -> Option<(&str, &str)> {
            match item {
                Item::Tool { turn, item, ended: None, .. } => Some((turn.as_str(), item.as_str())),
                _ => None,
            }
        }
        match &self.waiting {
            Waiting::No => None,
            Waiting::Item(named) => self.items.iter().rev().filter_map(running).find(|(_, item)| *item == named),
            Waiting::Last => self.items.iter().rev().find_map(running),
        }
    }

    /// What is shown changed in ways not told item by item: every item is
    /// laid out again when next drawn.
    fn changed(&self) {
        self.laid.borrow_mut().clear();
    }

    /// The item at `index` changed: it is laid out again when next drawn.
    fn touched(&self, index: usize) {
        if let Some(laid) = self.laid.borrow_mut().get_mut(index) {
            *laid = None;
        }
    }

    /// An item comes after the rest; one with a turn and a name is known
    /// by them from now.
    fn push(&mut self, item: Item) {
        if let Some(key) = Self::key(&item) {
            self.known.insert(key);
        }
        self.items.push(item);
    }

    /// Where the first item of `turn` is, where the turn shows something
    /// done but no words that began it.
    fn unbegun(&self, turn: &str) -> Option<usize> {
        let of_turn = |item: &Item| match item {
            Item::Prose { turn: t, .. }
            | Item::Tool { turn: t, .. }
            | Item::Steps { turn: t, .. }
            | Item::Compaction { turn: t, .. }
            | Item::Other { turn: t, .. }
            | Item::Activity { turn: t, .. }
            | Item::Ended { turn: t, .. } => t == turn,
            _ => false,
        };
        let begun = self.items.iter().any(|item| matches!(item, Item::Heard { turn: Some(t), .. } if t == turn));
        if begun { None } else { self.items.iter().position(of_turn) }
    }

    /// The items left after some were taken out: what is known and what
    /// was laid out are told anew.
    fn taken_out(&mut self) {
        self.known = self.items.iter().filter_map(Self::key).collect();
        self.changed();
    }

    fn key(item: &Item) -> Option<(String, String)> {
        match item {
            Item::Prose { item, turn, .. }
            | Item::Tool { item, turn, .. }
            | Item::Compaction { item, turn }
            | Item::Other { item, turn, .. }
            | Item::Activity { item, turn, .. }
                if !item.is_empty() =>
            {
                Some((turn.clone(), item.clone()))
            }
            _ => None,
        }
    }

    /// How many items there are.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// What the item at `index` is.
    pub fn seen(&self, index: usize) -> Seen<'_> {
        match self.items.get(index) {
            Some(Item::Sound { files, .. }) => Seen::Generated { files },
            Some(Item::Heard { text, turn, sending, attached, .. }) => {
                Seen::Heard { text, turn: turn.as_deref(), sending: sending.is_some(), files: attached }
            }
            Some(Item::Prose { kind: Prose::Message, text, turn, .. }) => Seen::Message { text, turn },
            Some(Item::Prose { kind: Prose::Thinking, text, .. }) => Seen::Thinking { text },
            Some(Item::Prose { kind: Prose::Plan, text, .. }) => Seen::Plan { text },
            Some(Item::Tool { tool, turn, item, .. }) => {
                Seen::Tool { tool, turn, open: self.details || self.open.contains(&(turn.clone(), item.clone())) }
            }
            Some(Item::Ended { turn, end }) => Seen::Ended { turn, end },
            Some(Item::Command { row }) => Seen::Command { row, open: self.open.contains(&command_key(row)) },
            _ => Seen::Other,
        }
    }

    /// Shows or hides what the tool at `index` was given and gave back.
    pub fn toggle_open(&mut self, index: usize) {
        let key = match self.items.get(index) {
            Some(Item::Tool { turn, item, .. }) => (turn.clone(), item.clone()),
            Some(Item::Command { row }) => command_key(row),
            _ => return,
        };
        if !self.open.remove(&key) {
            self.open.insert(key);
        }
        self.touched(index);
    }

    /// Shows or hides what each tool was given and gave back.
    pub fn toggle_details(&mut self) {
        self.changed();
        self.details = !self.details;
    }

    pub fn details(&self) -> bool {
        self.details
    }

    /// Shows only what was said, or every step again.
    pub fn set_said_only(&mut self, only: bool) {
        self.changed();
        self.said_only = only;
    }

    pub fn said_only(&self) -> bool {
        self.said_only
    }

    /// Whether any tool was used, so there are details to show.
    pub fn has_tools(&self) -> bool {
        self.items.iter().any(|item| matches!(item, Item::Tool { .. }))
    }

    /// How much of its context the session holds and how much it can.
    pub fn context(&self) -> Option<(u64, Option<u64>)> {
        self.context
    }

    /// The title the host gave the session.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// What came before, replacing what was shown; words being sent from
    /// here stay after it until the session says it heard them.
    pub fn history(&mut self, events: Vec<SessionEvent>) {
        let mut sending: Vec<Item> = Vec::new();
        for item in self.items.drain(..) {
            if matches!(item, Item::Heard { sending: Some(_), .. }) {
                sending.push(item);
            }
        }
        self.taken_out();
        for event in events {
            self.event(event);
        }
        for item in sending {
            if let Item::Heard { text, delivery, .. } = &item
                && self.heard_already(text, delivery.as_ref())
            {
                continue;
            }
            self.push(item);
        }
        self.changed();
    }

    /// Whether words sent from here are heard already: by their delivery
    /// where both tell one, else by the words.
    fn heard_already(&self, said: &str, sent: Option<&fastctx_types::NoticeId>) -> bool {
        self.items.iter().any(|item| match item {
            Item::Heard { text, delivery, sending: None, .. } => same(said, sent, text, delivery.as_ref()),
            _ => false,
        })
    }

    pub fn event(&mut self, event: SessionEvent) {
        let at = event.at;
        match event.happened {
            Happened::TurnStarted { .. } | Happened::Realtime { .. } | Happened::RealtimeGrew { .. } => {}
            Happened::Heard { turn, from, text, delivery, message, .. } => {
                let with = message.as_deref().map(SentFile::of).unwrap_or_default();
                // What a host tells its own model beside the conversation is
                // not the conversation's: its record leaves it out, and so
                // does what is shown as it happens.
                if from.is_none() && aside(&text) {
                    return;
                }
                // Where the World has no record of handing the words over,
                // as in a conversation forked from another, the host's
                // history carries them under the head note the World wrote.
                let (from, text) = match (from, user_words(&text)) {
                    (None, Some((machine, body))) => (Some(Speaker::User { machine }), body),
                    (from, _) => (from, text),
                };
                // Words sent from here are now heard: they keep their place.
                if matches!(from, Some(Speaker::User { .. }))
                    && let Some(Item::Heard {
                        sending,
                        turn: heard_turn,
                        from: heard_from,
                        delivery: sent,
                        attached,
                        ..
                    }) = self.items.iter_mut().find(|item| match item {
                        Item::Heard { text: said, delivery: sent, sending: Some(_), .. } => {
                            same(said, sent.as_ref(), &text, delivery.as_ref())
                        }
                        _ => false,
                    })
                {
                    *sending = None;
                    *heard_turn = turn;
                    *heard_from = from;
                    *attached = with;
                    if delivery.is_some() {
                        *sent = delivery;
                    }
                    self.changed();
                    return;
                }
                // Told already: the same delivery, or, where either tells
                // none, the same words in the same turn.
                let known = self.items.iter().any(|item| match item {
                    Item::Heard { text: said, turn: heard, delivery: told, .. } => match (told, &delivery) {
                        (Some(told), Some(delivery)) => told == delivery,
                        _ => *said == text && turn.is_some() && *heard == turn,
                    },
                    _ => false,
                });
                if !known {
                    // Words that began a turn come before what the turn did,
                    // as the host's record has them, though the World may
                    // have heard them only after the turn's first steps.
                    let first = match (&from, &turn) {
                        (Some(Speaker::User { .. }), Some(turn)) => self.unbegun(turn),
                        _ => None,
                    };
                    let heard = Item::Heard { from, text, turn, delivery, sending: None, attached: with, at: Some(at) };
                    match first {
                        Some(index) => {
                            self.items.insert(index, heard);
                            self.changed();
                        }
                        None => self.push(heard),
                    }
                }
            }
            Happened::Began { turn, item } | Happened::Updated { turn, item } => self.item(turn, item, at, false),
            Happened::Finished { turn, item } => self.item(turn, item, at, true),
            Happened::Grew { turn, item, part, text: more, .. } => match (self.position(&turn, &item), part) {
                (Some(index), Part::Text) => {
                    if let Item::Prose { text, laid, .. } = &mut self.items[index] {
                        text.push_str(&more);
                        laid.changed();
                        self.touched(index);
                    }
                }
                (Some(_), _) => {}
                // A message's first words can come before any word of it.
                (None, Part::Text) => self.push(Item::Prose {
                    at,
                    item,
                    turn,
                    kind: Prose::Message,
                    text: more,
                    writing: true,
                    laid: Laid::default(),
                    took: None,
                }),
                (None, Part::Output) => {}
            },
            Happened::Steps { turn, steps, note } => {
                match self.items.iter_mut().rev().find(|item| matches!(item, Item::Steps { turn: t, .. } if *t == turn))
                {
                    Some(Item::Steps { steps: shown, note: said, .. }) => {
                        *shown = steps;
                        *said = note;
                        self.changed();
                    }
                    _ => self.push(Item::Steps { turn, steps, note }),
                }
            }
            Happened::Context { used, window } => self.context = Some((used, window)),
            Happened::Titled { title } => self.title = Some(title),
            Happened::TurnEnded { turn, end } => self.ended(turn, end, at),
            Happened::DeliveryUncertain { .. } => {
                self.push(Item::Uncertain);
            }
            Happened::Health { health, turn } => self.health(health, turn),
            Happened::Changed { change: SessionChange::Metadata { metadata }, .. } => {
                if let Some(row) = commands::told(&metadata) {
                    self.command(row);
                } else if let Some(sound) = fastctx_types::session::generated::Sound::read(&metadata) {
                    let files = sound
                        .files
                        .into_iter()
                        .map(|file| SentFile {
                            name: file.file.name.clone(),
                            size: Some(file.file.size),
                            mime: Some(file.file.media_type.clone()),
                            source: file.into(),
                        })
                        .collect();
                    self.push(Item::Sound { files, missing: sound.missing });
                }
            }
            Happened::Changed { change, turn } => {
                if let Some(health) = change.health() {
                    self.health(health, turn);
                }
            }
        }
    }

    /// The files the change `item` of `turn` touches.
    pub fn edited(&self, turn: &str, item: &str) -> Vec<String> {
        match self.position(turn, item).map(|index| &self.items[index]) {
            Some(Item::Tool { tool, .. }) => match &tool.does {
                Does::Edit { changes } => changes.iter().map(|change| change.path.clone()).collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Whether the compaction the command `id` asked for is not shown: no
    /// compaction stands after where the command began. Its host writes one
    /// in its record, which is told only when the record is read again.
    pub fn compaction_unshown(&self, id: &str) -> bool {
        let Some(began) = self.items.iter().rposition(|item| matches!(item, Item::Command { row } if row.id == id))
        else {
            return false;
        };
        !self.items[began..].iter().any(|item| matches!(item, Item::Compaction { .. }))
    }

    /// A command moved on: it is shown from when it began, where it first
    /// appeared; one still waiting its turn is not, nor one withdrawn.
    fn command(&mut self, row: PendingControl) {
        let shown =
            self.items.iter().rposition(|item| matches!(item, Item::Command { row: shown } if shown.id == row.id));
        match shown {
            Some(index) => {
                self.items[index] = Item::Command { row: Box::new(row) };
                self.touched(index);
            }
            None if matches!(row.state, ControlState::Waiting | ControlState::Cancelled) => {}
            None => self.push(Item::Command { row: Box::new(row) }),
        }
    }

    /// Something of the session's own health, shown once however often the
    /// host repeats it in a row.
    fn health(&mut self, health: Health, turn: Option<String>) {
        let failed_turn = turn.filter(|_| health.kind == HealthKind::Error);
        let repeat = matches!(self.items.last(), Some(Item::Health { health: last, failed_turn: own })
            if *last == health && *own == failed_turn);
        if !repeat {
            self.push(Item::Health { health, failed_turn });
        }
    }

    /// An item began or finished: shown where it first appeared, as it now
    /// stands.
    fn item(&mut self, turn: String, native: fastctx_types::session::Item, at: Timestamp, finished: bool) {
        let started_at = native.started_at.unwrap_or(at);
        let id = native.id;
        if let Some(draft) = &native.draft {
            self.renamed(&turn, draft, &id);
        }
        let what = native.what;
        if let What::Message { text } = &what
            && self.replaces_end(&turn, &id, text)
            && id.is_empty()
        {
            return;
        }
        let prose = |kind, text: String, took: Option<u64>| Item::Prose {
            at: started_at,
            item: id.clone(),
            turn: turn.clone(),
            kind,
            text,
            writing: !finished,
            laid: Laid::default(),
            took,
        };
        let fresh = match what {
            What::Message { text } => prose(Prose::Message, text, None),
            What::Thinking { text, duration_ms } => prose(Prose::Thinking, text, duration_ms),
            What::Plan { text } => prose(Prose::Plan, text, None),
            What::AgentActivity { path, activity, .. } => Item::Activity {
                at: started_at,
                item: id.clone(),
                turn: turn.clone(),
                text: format!("{path}: {activity}"),
            },
            What::Tool(tool) => {
                let ended = match tool.status {
                    ToolStatus::Running => None,
                    ToolStatus::Unknown => Some((at, Use::Unknown)),
                    ToolStatus::Done => Some((at, Use::Done)),
                    ToolStatus::Failed => Some((at, Use::Failed)),
                    ToolStatus::Declined => Some((at, Use::Declined)),
                    ToolStatus::Cut => Some((at, Use::Cut)),
                };
                Item::Tool {
                    item: id.clone(),
                    turn: turn.clone(),
                    tool,
                    at: started_at,
                    ended: if finished { ended } else { None },
                }
            }
            // Shown once it is done: the context it leaves is what counts.
            What::Compaction if !finished => return,
            What::Compaction => Item::Compaction { item: id.clone(), turn: turn.clone() },
            // A completed item can remove a transient placeholder, for
            // example an image attempt that ended without an image.
            What::Hidden { .. } => {
                if !id.is_empty() {
                    self.items.retain(|shown| match shown {
                        Item::Prose { item, turn: own, .. }
                        | Item::Tool { item, turn: own, .. }
                        | Item::Compaction { item, turn: own }
                        | Item::Other { item, turn: own, .. }
                        | Item::Activity { item, turn: own, .. } => item != &id || own != &turn,
                        _ => true,
                    });
                    self.taken_out();
                }
                return;
            }
            // A kind the World does not know is shown for what the host
            // called it, once it is done.
            What::Other { .. } if !finished => return,
            What::Other { host_kind } => Item::Other { item: id.clone(), turn: turn.clone(), kind: host_kind.clone() },
        };
        if id.is_empty() {
            self.push(fresh);
            return;
        }
        match self.position(&turn, &id) {
            Some(index) => {
                self.touched(index);
                let shown = &mut self.items[index];
                let began = match shown {
                    Item::Tool { at, .. } => Some(*at),
                    _ => None,
                };
                let empty_now = matches!(&fresh, Item::Prose { text, .. } if text.is_empty());
                match (shown, fresh) {
                    // A message still being written keeps what it has
                    // until its whole text comes.
                    (Item::Prose { writing: true, .. }, _) if !finished && empty_now => {}
                    (
                        Item::Prose { text, writing, laid, took, .. },
                        Item::Prose { text: whole, writing: still, took: given, .. },
                    ) => {
                        *text = whole;
                        *writing = still;
                        *took = given.or(*took);
                        laid.changed();
                    }
                    (Item::Activity { text, .. }, Item::Activity { text: current, .. }) => *text = current,
                    (shown @ Item::Tool { .. }, Item::Tool { item, turn, tool, ended, .. }) => {
                        *shown = Item::Tool { item, turn, tool, at: began.unwrap_or(at), ended };
                    }
                    (shown, fresh) => *shown = fresh,
                }
            }
            None => self.push(fresh),
        }
    }

    /// An item its host kept under a name of its own after it streamed as
    /// `draft`: the shown draft becomes that item where it stands; a copy
    /// already read from the host's record stays the one shown.
    fn renamed(&mut self, turn: &str, draft: &str, id: &str) {
        if self.position(turn, id).is_some() {
            self.items.retain(|item| !Self::named(item, turn, draft));
            self.taken_out();
        } else if let Some(index) = self.position(turn, draft)
            && let Item::Prose { item, .. }
            | Item::Tool { item, .. }
            | Item::Compaction { item, .. }
            | Item::Other { item, .. }
            | Item::Activity { item, .. } = &mut self.items[index]
        {
            *item = id.to_string();
            self.known.remove(&(turn.to_string(), draft.to_string()));
            self.known.insert((turn.to_string(), id.to_string()));
        }
    }

    fn named(item: &Item, turn: &str, id: &str) -> bool {
        match item {
            Item::Prose { item, turn: own, .. }
            | Item::Tool { item, turn: own, .. }
            | Item::Compaction { item, turn: own }
            | Item::Other { item, turn: own, .. }
            | Item::Activity { item, turn: own, .. } => item == id && own == turn,
            _ => false,
        }
    }

    /// Where the item `id` of `turn` is: looked for from the end, where
    /// what is still changing is, and not at all where none is known.
    fn position(&self, turn: &str, id: &str) -> Option<usize> {
        if !self.known.contains(&(turn.to_string(), id.to_string())) {
            return None;
        }
        self.items.iter().rposition(|item| Self::named(item, turn, id))
    }

    /// Words the user is sending; returns the number they are known by
    /// until the World answers.
    pub fn sending(&mut self, text: String, here: Option<MachineName>) -> u64 {
        self.changed();
        let local = self.next_local;
        self.next_local += 1;
        let from = here.map(|machine| Speaker::User { machine });
        self.push(Item::Heard {
            from,
            text,
            turn: None,
            delivery: None,
            sending: Some(Sending { local, state: SendState::Going }),
            attached: Vec::new(),
            at: Some(Timestamp::now()),
        });
        local
    }

    /// What became of words sent from here.
    pub fn landed(&mut self, local: u64, landed: Landed, machine: MachineName) {
        self.changed();
        if let Some(sending) = self.sending_mut(local) {
            sending.state = SendState::Landed(landed, machine);
        }
    }

    /// The words sent from here as `local` went as `said` — the line beside
    /// their attachment, where they went as one — under `delivery`, where
    /// the World told it.
    pub fn resaid(&mut self, local: u64, said: String, delivery: Option<fastctx_types::NoticeId>) {
        let Some(at) = self
            .items
            .iter()
            .position(|item| matches!(item, Item::Heard { sending: Some(sending), .. } if sending.local == local))
        else {
            return;
        };
        // Heard already as it went: under its delivery, wherever the history
        // placed it; told none, the same words come in after these were
        // shown sending, not earlier ones alike.
        let heard = match &delivery {
            Some(sent) => self
                .items
                .iter()
                .any(|item| matches!(item, Item::Heard { delivery: Some(heard), sending: None, .. } if heard == sent)),
            None => self.items[at + 1..]
                .iter()
                .any(|item| matches!(item, Item::Heard { text, sending: None, .. } if *text == said)),
        };
        self.changed();
        if heard {
            self.items.remove(at);
            self.taken_out();
            return;
        }
        if let Item::Heard { text, delivery: sent, .. } = &mut self.items[at] {
            *text = said;
            if delivery.is_some() {
                *sent = delivery;
            }
        }
    }

    /// Words that did not go; why is the kernel's, not the interface's to
    /// show (`AGENTS.md`, 文案).
    /// The words shown sending as `local` are shown no more: they wait in
    /// the conversation's line, or never went.
    pub fn unsend(&mut self, local: u64) {
        let before = self.items.len();
        self.items.retain(|item| !matches!(item, Item::Heard { sending: Some(sending), .. } if sending.local == local));
        if self.items.len() != before {
            self.taken_out();
        }
    }

    pub fn failed(&mut self, local: u64) {
        self.changed();
        if let Some(sending) = self.sending_mut(local) {
            sending.state = SendState::Failed;
        }
    }

    fn sending_mut(&mut self, local: u64) -> Option<&mut Sending> {
        self.items.iter_mut().find_map(|item| match item {
            Item::Heard { sending: Some(sending), .. } if sending.local == local => Some(sending),
            _ => None,
        })
    }

    pub fn note(&mut self, text: String, role: Role) {
        self.push(Item::Note { text, role });
    }

    /// Whether anything shown is happening now.
    pub fn moving(&self) -> bool {
        self.items.iter().any(|item| {
            matches!(item, Item::Tool { ended: None, .. } | Item::Prose { writing: true, .. })
                || matches!(item, Item::Heard { sending: Some(Sending { state: SendState::Going, .. }), .. })
                || matches!(item, Item::Command { row } if row.state == ControlState::Running)
        })
    }

    /// The conversation laid out in `width` cells, item by item. The words
    /// that went in sit behind `❯` on a band; what the agent writes sits on
    /// the ground unmarked; its thinking is quieter, whole while it thinks
    /// and its first line once it has; the tools it uses in a row form one
    /// group, a line each, with a bar on the left whose colour says how
    /// each went. A blank line comes before each block. A turn that
    /// completed says nothing more; one that did not says how it ended.
    ///
    /// An item is laid out when it changes, or the width does; words still
    /// being written and tools still running breathe and count their
    /// seconds, and are laid out each time.
    pub fn blocks(&self, ctx: &Ctx, width: usize) -> Vec<Block> {
        // The lines kept were laid out for a width alone.
        let name_width = 0;
        let mut laid = self.laid.borrow_mut();
        if self.laid_for.get() != (width, name_width) {
            laid.clear();
            self.laid_for.set((width, name_width));
        }
        laid.resize(self.items.len(), None);
        let mut blocks = Vec::with_capacity(self.items.len());
        let mut any = false;
        for (index, item) in self.items.iter().enumerate() {
            let moving = matches!(item, Item::Prose { writing: true, .. } | Item::Tool { ended: None, .. })
                || matches!(item, Item::Heard { sending: Some(Sending { state: SendState::Going, .. }), .. })
                || matches!(item, Item::Command { row } if row.state == ControlState::Running);
            let lines = match &laid[index] {
                Some(lines) if !moving => lines.clone(),
                _ => {
                    let lines = Arc::new(self.content(ctx, item, width));
                    laid[index] = (!moving).then(|| lines.clone());
                    lines
                }
            };
            // One blank line between blocks, never first; none before what
            // a host says of its health.
            let joined = matches!(item, Item::Health { .. });
            let blank = any && !lines.is_empty() && !joined;
            any |= !lines.is_empty();
            blocks.push(Block { blank, lines });
        }
        blocks
    }

    /// The whole conversation as lines, one after another.
    pub fn lines(&self, ctx: &Ctx, width: usize) -> Arc<Vec<Line<'static>>> {
        let mut out = Vec::new();
        for block in self.blocks(ctx, width) {
            if block.blank {
                out.push(Line::default());
            }
            out.extend(block.lines.iter().cloned());
        }
        Arc::new(out)
    }

    /// One item's lines. Everything read begins two cells in, behind the
    /// column a step's dot stands in; the user's own words fill the width
    /// on their ground.
    fn content(&self, ctx: &Ctx, item: &Item, width: usize) -> Vec<Line<'static>> {
        let look = &ctx.look;
        let inner = width.saturating_sub(EDGE);
        let mut out: Vec<Line<'static>> = Vec::new();
        let step = matches!(
            item,
            Item::Prose { kind: Prose::Thinking, .. }
                | Item::Tool { .. }
                | Item::Steps { .. }
                | Item::Other { .. }
                | Item::Activity { .. }
        );
        let generated =
            matches!(item, Item::Tool { tool, .. } if tool.name == "image_generation" && tool.server.is_none());
        if self.said_only && step && !generated {
            return out;
        }
        match item {
            Item::Sound { files, missing } => {
                for file in files {
                    let size = file.size.map(text::size).unwrap_or_default();
                    out.extend(text::wrap_plain(
                        &format!("Sound  {}  {size}", file.name),
                        look.text(Role::Link),
                        inner,
                    ));
                }
                if !missing.is_empty() {
                    let label = ctx.words.pick("没有保存", "Not saved");
                    out.extend(text::wrap_plain(
                        &format!("Sound  {label}: {}", missing.join(", ")),
                        look.text(Role::Caution),
                        inner,
                    ));
                }
            }
            Item::Heard { from, text, sending, attached, at, .. } => {
                // What the World or another agent told it in a form known
                // is said in the interface's words, not as the user's are.
                let relayed = match from {
                    Some(Speaker::World) => told::lines(ctx, true, text, inner, self.details),
                    Some(Speaker::Resident { .. }) => told::lines(ctx, false, text, inner, self.details),
                    _ => None,
                };
                if let Some(lines) = relayed {
                    return edged(lines);
                }
                if let Some(label) = self.speaker(ctx, from.as_ref(), sending.is_some()) {
                    out.extend(edged(vec![Line::from(Span::styled(label, look.text(Role::Muted)))]));
                }
                // The files that went with them, under them on their ground.
                let files = (!attached.is_empty()).then(|| {
                    let names: Vec<String> = attached
                        .iter()
                        .map(|file| match file.size {
                            Some(size) => format!("{} {}", file.name, text::size(size)),
                            None => file.name.clone(),
                        })
                        .collect();
                    format!("{}  {}", ctx.words.attach_title(), names.join("   "))
                });
                let when = at.map(|at| crate::words::clock(at, ctx.now));
                out.extend(said(ctx, text, when.as_deref(), files.as_deref(), width));
                if let Some(sending) = sending {
                    out.extend(edged(sent(ctx, &sending.state, inner)));
                }
                return out;
            }
            Item::Prose { kind: Prose::Thinking, text, writing, laid, took, .. } => {
                out.extend(thinking(ctx, text, *writing, *took, laid, inner));
            }
            Item::Prose { kind, text, writing, laid, .. } => {
                // The hold's sentence is the World's, not the model's: said
                // as the interface says an allowance reached.
                let held = (*kind == Prose::Message && !*writing).then(|| crate::problem::held_of(text)).flatten();
                if let Some(reached) = held {
                    out.extend(text::wrap_plain(&ctx.words.allowance_used(&reached), look.text(Role::Caution), inner));
                    return edged(out);
                }
                if *kind == Prose::Plan {
                    out.push(Line::from(Span::styled(ctx.words.plan().to_string(), look.text(Role::Muted))));
                }
                let mut lines = laid.lines(ctx, text, inner);
                if *writing {
                    cursor(ctx, &mut lines, inner);
                }
                out.extend(lines);
            }
            Item::Tool { tool, at, ended, turn, item } => {
                // The dot stands before the edge; what came of the step
                // hangs under what it did.
                let open = self.details || self.open.contains(&(turn.clone(), item.clone()));
                let waits = self.waiting_key() == Some((turn.as_str(), item.as_str()));
                let mut lines = vec![step::title(ctx, tool, *at, *ended, self.here.as_ref(), width, waits)];
                lines.extend(edged(step::under(ctx, tool, open, inner)));
                return lines;
            }
            Item::Steps { steps, note, .. } => out.extend(steps_lines(ctx, steps, note.as_deref(), inner)),
            Item::Compaction { .. } => {
                out.push(Line::from(Span::styled(ctx.words.compacted().to_string(), look.text(Role::Faint))));
            }
            Item::Other { kind, .. } => {
                let line = Line::from(Span::styled(ctx.words.block(kind), look.text(Role::Faint)));
                out.push(paint::fit_line(&line, inner));
            }
            Item::Activity { text, .. } => {
                let line = Line::from(Span::styled(text::first_line(text), look.text(Role::Faint)));
                out.push(paint::fit_line(&line, inner));
            }
            Item::Ended { end, .. } => out.extend(ended(ctx, end, inner)),
            Item::Health { health, .. } => {
                let said = format!("! {}", health_said(ctx, health));
                out.extend(text::wrap_plain(&said, look.text(Role::Caution), inner));
            }
            Item::Command { row } => {
                out.extend(commands::lines(ctx, row, self.open.contains(&command_key(row)), inner));
            }
            Item::Note { text, role } => out.extend(text::wrap_plain(text, look.text(*role), inner)),
            Item::Uncertain => {
                out.extend(text::wrap_plain(ctx.words.landing_unknown(), look.text(Role::Caution), inner));
            }
        }
        edged(out)
    }

    /// Who words that went in came from, when it needs saying: not for the
    /// user's own, typed on this machine.
    fn speaker(&self, ctx: &Ctx, from: Option<&Speaker>, sending: bool) -> Option<String> {
        match from {
            None if sending => None,
            Some(Speaker::User { machine }) if self.here.as_ref() == Some(machine) => None,
            Some(Speaker::User { machine }) => Some(format!("{} · {machine}", ctx.words.you())),
            Some(Speaker::Resident { address }) => {
                Some(format!("{}  {}", who::address_name(ctx, address), address.resident))
            }
            Some(Speaker::Page { page }) => Some(page.to_string()),
            Some(Speaker::World) => Some(ctx.words.the_world().to_string()),
            // Words whose speaker the World has no record of are the
            // user's, typed in the host's own interface or carried over by
            // a fork: they need no name either.
            None => None,
        }
    }
}

/// Whether words that went in are a host's note to its model and nothing
/// else: one `<system-reminder>` from end to end.
fn aside(text: &str) -> bool {
    let text = text.trim();
    text.strip_prefix("<system-reminder>")
        .and_then(|rest| rest.strip_suffix("</system-reminder>"))
        .is_some_and(|inner| !inner.contains("<system-reminder>"))
}

/// The user's own words as the World handed them to a session, under the
/// head note it writes (`fastctx-hands/src/told.rs`): the machine they were
/// said on, and the words.
fn user_words(text: &str) -> Option<(MachineName, String)> {
    let rest = text.strip_prefix("=== from the user, on ")?;
    let (machine, body) = rest.split_once(" ===")?;
    let body = body.strip_prefix("\r\n").or_else(|| body.strip_prefix('\n'))?;
    Some((machine.parse().ok()?, body.to_string()))
}

/// What a command is known by among the items shown open.
fn command_key(row: &PendingControl) -> (String, String) {
    (String::new(), format!("c:{}", row.id))
}

/// The breathing mark after text still being written.
fn cursor(ctx: &Ctx, lines: &mut Vec<Line<'static>>, width: usize) {
    let breath = ctx.look.faded(Role::Accent, ctx.breath);
    match lines.last_mut() {
        Some(line) if text::line_width(line) + 2 <= width => line.spans.push(Span::styled(" ▌", breath)),
        _ => lines.push(Line::from(Span::styled("▌", breath))),
    }
}

/// What the agent shows of its thinking: `Thinking…`, whole and faint while
/// it thinks; once it has, `Thought for 4s` where the host said how long
/// (`Thought` where not), and its first line, as the official apps fold it. Thinking whose words
/// the host kept (Claude's mostly are) is the line alone.
fn thinking(ctx: &Ctx, text: &str, writing: bool, took: Option<u64>, laid: &Laid, width: usize) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let said = match took {
        _ if writing => ctx.words.thinking().to_string(),
        Some(ms) => ctx.words.thought_for(ms),
        None => ctx.words.thought().to_string(),
    };
    let label = Span::styled(format!("{said}  "), look.text(Role::Faint));
    if text.trim().is_empty() {
        let mut lines = vec![Line::from(label)];
        if writing {
            cursor(ctx, &mut lines, width);
        }
        return lines.iter().map(|line| paint::fit_line(line, width)).collect();
    }
    if !writing {
        let first = text.lines().map(|line| line.trim().trim_matches('*').trim()).find(|line| !line.is_empty());
        let line = Line::from(vec![label, Span::styled(first.unwrap_or_default().to_string(), look.text(Role::Faint))]);
        return vec![paint::fit_line(&line, width)];
    }
    let mut lines = laid.lines(ctx, text, width);
    for line in &mut lines {
        for span in &mut line.spans {
            span.style = span.style.patch(look.text(Role::Faint));
        }
    }
    cursor(ctx, &mut lines, width);
    let mut out = vec![Line::from(label)];
    out.extend(lines);
    out
}

/// The agent's steps, one a line: done ones quiet, the one being done
/// marked, the rest waiting.
fn steps_lines(ctx: &Ctx, steps: &[Step], note: Option<&str>, width: usize) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let mut out = vec![Line::from(Span::styled(ctx.words.steps().to_string(), look.text(Role::Muted)))];
    if let Some(note) = note.filter(|note| !note.trim().is_empty()) {
        out.extend(text::wrap_plain(note, look.text(Role::Faint), width));
    }
    for step in steps {
        let (mark, mark_role, role) = match step.status {
            StepStatus::Done => (step::DOT, Role::Alive, Role::Faint),
            StepStatus::Doing => (step::DOT, Role::Text, Role::Text),
            StepStatus::Pending => (step::HOLLOW, Role::Faint, Role::Muted),
        };
        let line = Line::from(vec![
            Span::styled(format!("{mark} "), look.text(mark_role)),
            Span::styled(text::first_line(&step.text), look.text(role)),
        ]);
        out.push(paint::fit_line(&line, width));
    }
    out
}

/// How far in everything read begins: behind the column the dot of a step
/// stands in.
const EDGE: usize = 2;

/// `lines` behind `mark`: the mark and a space before the first, as much
/// room before the rest.
fn behind(mark: Span<'static>, lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    lines
        .into_iter()
        .enumerate()
        .map(|(index, mut line)| {
            let lead = if index == 0 { vec![mark.clone(), Span::raw(" ")] } else { vec![Span::raw("  ")] };
            line.spans.splice(0..0, lead);
            line
        })
        .collect()
}

/// `lines`, each begun on the edge everything read begins on.
fn edged(lines: Vec<Line<'static>>) -> Vec<Line<'static>> {
    lines
        .into_iter()
        .map(|mut line| {
            line.spans.insert(0, Span::raw(" ".repeat(EDGE)));
            line
        })
        .collect()
}

/// Words that went in, on a ground of their own across the column, half a
/// row of it above and below them; when they were said at the right end of
/// their first row, the files that went with them under them. Without a
/// colour for the ground, behind `›` alone.
fn said(ctx: &Ctx, words: &str, when: Option<&str>, attached: Option<&str>, width: usize) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let Some(ground) = look.color(Role::Bubble) else {
        let lines = text::wrap_plain(words, look.text(Role::Text), width.saturating_sub(EDGE));
        let mut out = behind(Span::styled("›", look.text(Role::Muted)), lines);
        if let Some(attached) = attached {
            out.push(paint::fit_line(
                &Line::from(Span::styled(format!("  {attached}"), look.text(Role::Faint))),
                width,
            ));
        }
        return out;
    };
    let style = look.bubble();
    let quiet = match look.color(Role::Faint) {
        Some(faint) => style.fg(faint),
        None => style,
    };
    let half = |block: &str| Line::from(Span::styled(block.repeat(width), look.text(Role::Ground).fg(ground)));
    let filled = |mut line: Line<'static>, stamp: Option<&str>| {
        line.spans.insert(0, Span::styled(" ".repeat(EDGE), style));
        let used = text::line_width(&line);
        let stamp = stamp.filter(|stamp| used + text::width(stamp) + 2 * EDGE <= width);
        let stamped = stamp.map_or(0, |stamp| text::width(stamp) + EDGE);
        line.spans.push(Span::styled(" ".repeat(width.saturating_sub(used + stamped)), style));
        if let Some(stamp) = stamp {
            line.spans.push(Span::styled(format!("{stamp}{}", " ".repeat(EDGE)), quiet));
        }
        line
    };
    let mut out = vec![half("▄")];
    let room = width.saturating_sub(2 * EDGE);
    for (index, line) in text::wrap_plain(words, style, room).into_iter().enumerate() {
        out.push(filled(line, when.filter(|_| index == 0)));
    }
    if let Some(attached) = attached {
        let line = paint::fit_line(&Line::from(Span::styled(attached.to_string(), quiet)), room);
        out.push(filled(line, None));
    }
    out.push(half("▀"));
    out
}

/// What the World said of words sent from here.
fn sent(ctx: &Ctx, state: &SendState, width: usize) -> Vec<Line<'static>> {
    let words = &ctx.words;
    let (text, role) = match state {
        SendState::Going => (words.sending().to_string(), Role::Faint),
        SendState::Failed => (words.not_sent().to_string(), Role::Wrong),
        SendState::Landed(landed, machine) => match landed {
            Landed::NewTurn { .. } => return Vec::new(),
            Landed::JoinedTurn { .. } => (words.joined_turn().to_string(), Role::Faint),
            Landed::Handed { .. } => (words.handed().to_string(), Role::Faint),
            Landed::Uncertain { .. } => (words.landing_unknown().to_string(), Role::Caution),
            Landed::Sent => (words.sent_to(machine.as_str()), Role::Faint),
            Landed::Waiting { why, answered } => {
                let mut text = match why {
                    Some(_) => words.waiting_to_deliver().to_string(),
                    None => words.waiting_for_call().to_string(),
                };
                if !answered {
                    text.push_str(words.no_turn_end_known());
                }
                (text, Role::Caution)
            }
        },
    };
    text::wrap_plain(&text, ctx.look.text(role), width)
}

/// How a turn ended: what it took, where it completed and its host said;
/// how it ended, where it did not.
fn ended(ctx: &Ctx, end: &TurnEnd, width: usize) -> Option<Line<'static>> {
    let words = &ctx.words;
    let reason = words.turn_reason(end);
    let (said, role) = match &end.how {
        TurnHow::Completed => (ended::line(ctx, end)?, Role::Faint),
        TurnHow::Failed => (words.turn_failed(reason.as_deref()), Role::Wrong),
        // Stopped by someone, not cut short by anything going wrong.
        TurnHow::Interrupted if reason.is_none() => (words.turn_stopped().to_string(), Role::Muted),
        TurnHow::Interrupted => (words.turn_interrupted(reason.as_deref()), Role::Caution),
        TurnHow::Other(how) => (words.turn_ended_as(how), Role::Muted),
    };
    Some(paint::fit_line(&Line::from(Span::styled(said, ctx.look.text(role))), width))
}

/// How Claude Code begins saying it unloaded the World's plugin
/// (`fastctx-node` `claude::plugin_gone::UNLOADED`).
const PLUGIN_UNLOADED: &str = "Claude Code unloaded the World's plugin";

/// A host's word on the session's health, in a plain line: its kind in
/// plain words, as what it said is often the kernel's, not the interface's
/// to show; a turn stopped at an assistance's allowance says so and until
/// when, as the graphical interface says it.
fn health_said(ctx: &Ctx, health: &Health) -> String {
    if health.kind == HealthKind::Warning
        && let Some(reached) = crate::problem::allowance_of(&health.text)
    {
        return ctx.words.allowance_used(&reached);
    }
    if health.kind == HealthKind::ToolsMissing && health.text.starts_with(PLUGIN_UNLOADED) {
        return ctx.words.plugin_unloaded().to_string();
    }
    ctx.words.health(health.kind).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(delivery: &str, text: &str) -> SessionEvent {
        SessionEvent {
            at: Timestamp::from_second(1_800_000_000).unwrap(),
            happened: Happened::Heard {
                delivery: Some(delivery.parse().unwrap()),
                turn: Some("t1".into()),
                from: Some(Speaker::User { machine: "desk".parse().unwrap() }),
                text: text.into(),
                message: None,
                notice: None,
            },
        }
    }

    /// The words shown, each with whether it is still being sent.
    fn shown(transcript: &Transcript) -> Vec<(String, bool)> {
        transcript
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Heard { text, sending, .. } => Some((text.clone(), sending.is_some())),
                _ => None,
            })
            .collect()
    }

    const LINE: &str = "(the words are in the attached file)";

    /// The history brings the words as they went before the World answers:
    /// told their delivery, the words sent are those, wherever they stand.
    #[test]
    fn words_heard_before_the_answer_are_shown_once() {
        let mut transcript = Transcript::new(None);
        let local = transcript.sending("a long paste".into(), None);
        transcript.history(vec![heard("desk-j-000001", LINE)]);
        transcript.resaid(local, LINE.into(), Some("desk-j-000001".parse().unwrap()));
        assert_eq!(shown(&transcript), vec![(LINE.to_string(), false)]);
    }

    /// Two long pastes go as the same line: the first heard is not taken
    /// for the second, still being sent.
    #[test]
    fn alike_words_of_another_send_are_not_these() {
        let mut transcript = Transcript::new(None);
        let first = transcript.sending("first long paste".into(), None);
        let second = transcript.sending("second long paste".into(), None);
        transcript.event(heard("desk-j-000001", LINE));
        transcript.resaid(second, LINE.into(), Some("desk-j-000002".parse().unwrap()));
        transcript.resaid(first, LINE.into(), Some("desk-j-000001".parse().unwrap()));
        assert_eq!(shown(&transcript), vec![(LINE.to_string(), true), (LINE.to_string(), false)]);
        transcript.event(heard("desk-j-000002", LINE));
        assert_eq!(shown(&transcript), vec![(LINE.to_string(), false), (LINE.to_string(), false)]);
    }

    /// Both heard before either is answered: alike words in one turn under
    /// two deliveries are two.
    #[test]
    fn alike_words_under_two_deliveries_are_two() {
        let mut transcript = Transcript::new(None);
        let first = transcript.sending("first long paste".into(), None);
        let second = transcript.sending("second long paste".into(), None);
        transcript.event(heard("desk-j-000001", LINE));
        transcript.event(heard("desk-j-000002", LINE));
        transcript.resaid(first, LINE.into(), Some("desk-j-000001".parse().unwrap()));
        transcript.resaid(second, LINE.into(), Some("desk-j-000002".parse().unwrap()));
        assert_eq!(shown(&transcript), vec![(LINE.to_string(), false), (LINE.to_string(), false)]);
    }
}
