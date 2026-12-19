//! What waits to go to one member on its control connection, and in what
//! order (`world-concurrency.md`, 机器之间).
//!
//! The welcome first, always: no backlog keeps a member from coming in.
//! Then three lanes. What answers or ends something goes first: pongs,
//! answers, the calls the member is to take, statuses, receipts, refusals.
//! Then, in turn, letters, which the member's mailbox puts here a window at
//! a time (`crate::mailbox`), and notices that a newer one replaces or merges
//! with: the directory changed, a project's ledger changed, the network's
//! versions, what is afoot on a machine, a conversation to delete, a package
//! to fetch. The first lane has `BURST` frames in a row at most before a
//! letter or a notice has its turn, so neither waits for long behind it; a
//! notice that takes several frames goes a frame at a turn, so a pong never
//! waits behind all of it.
//!
//! Within the first lane, what fits one frame (a pong, a call to take, a
//! status, a short answer) goes before the parts of an answer too large for
//! one: a stop or a word for a conversation never waits behind megabytes of
//! someone's history. The parts of one answer keep their order.
//!
//! Each lane is bounded where things are queued. The first by count and
//! bytes, and notices by count. Status notices own bounded cursors into
//! shared immutable snapshots, plus at most one frame and one pending item
//! while draining; they never encode the whole snapshot into this queue.
//! Snapshot bodies belong to the current status and reader baselines, not
//! the cursor budget. Letters are bounded by the mailbox's window.

mod afoot;
mod drain;
mod versions;
pub(crate) use versions::Snapshot as VersionSnapshot;

use fastctx_platform::sync::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fastctx_net::directory::View;
use fastctx_net::wire::{Down, Refusal, Told};
use fastctx_types::MachineName;
use fastctx_types::access::TownId;
use tokio::sync::{Notify, watch};

use crate::{Out, views::Projection};

mod answers;

pub(crate) use answers::too_large_in_parts;

/// The most frames of the first lane that may wait for a member.
const URGENT: usize = 4096;
/// The most bytes of the first lane that may wait for a member. A full-size
/// answer's JSON text can double when escaped; leave room for its envelopes.
const URGENT_BYTES: usize = 2 * fastctx_net::wire::PARTS_AT_MOST + fastctx_net::wire::MAX_CONTROL_FRAME;
/// The most notices that may wait for a member: one of a kind and subject
/// merges with the next, so only a member that reads nothing piles them up.
const NOTICES: usize = 16384;
/// How many frames of the first lane go in a row while letters or notices
/// wait.
const BURST: usize = 32;
/// How long an answer of the asset service waits untaken before it goes
/// unsent: its asker waits a minute for it from before it was queued, every
/// release alike (`fastctx_net::link::within`), and then asks again. Written
/// later, it only held up what the member still waited for; on a line too
/// slow for what is asked of it, answers so kept made it ask again and again
/// until its lane overflowed, it was let go, and came back to ask once more.
const ANSWER_KEPT: Duration = Duration::from_secs(60);

/// What the first lanes of every member together may hold: an eighth of the
/// machine's memory, from 128 MiB to 2 GiB. Each member's lane is bound on
/// its own (`URGENT_BYTES`); ten thousand members each near that bound would
/// hold hundreds of gigabytes (`specs/world-foundation.md`, 宪法第三条). A
/// member whose answer finds no room is let go, as one that took too little
/// of its own lane is, and connects again.
struct Pool {
    used: std::sync::atomic::AtomicUsize,
    bytes: usize,
    /// How much of it was used, told in the hub's health.
    noted: &'static fastctx_platform::health::Bound,
}

fn pool() -> &'static Pool {
    static POOL: std::sync::OnceLock<Pool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let physical = fastctx_platform::memory::physical().unwrap_or(1 << 30);
        Pool {
            used: std::sync::atomic::AtomicUsize::new(0),
            bytes: usize::try_from((physical / 8).clamp(128 << 20, 2 << 30)).unwrap_or(usize::MAX),
            noted: fastctx_platform::health::bound("hub.output"),
        }
    })
}

impl Pool {
    /// Takes `bytes` of it; whether there was room.
    fn take(&self, bytes: usize) -> bool {
        use std::sync::atomic::Ordering;
        let taken = self
            .used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes).filter(|after| *after <= self.bytes)
            })
            .is_ok();
        self.noted.note(self.used.load(Ordering::Relaxed), self.bytes);
        taken
    }

    fn give(&self, bytes: usize) {
        self.used.fetch_sub(bytes, std::sync::atomic::Ordering::AcqRel);
    }
}

/// The part of the pool a member's first lane holds, given back when the
/// lane lets its frames go, however it does.
#[derive(Default)]
struct Charge(usize);

impl Drop for Charge {
    fn drop(&mut self) {
        pool().give(self.0);
    }
}

/// What a member's writer is to do next.
pub(crate) enum Next {
    /// Write these, in order.
    Frames(Vec<Down>),
    /// Already encoded when the queue charged its bytes.
    Answer(answers::Encoded),
    /// Say why, then close.
    End(Refusal),
    /// The member left too much untaken: let it go, saying this.
    Overflowed(String),
}

/// How much waits in a queue, lane by lane.
#[derive(Clone, Copy)]
pub(crate) struct Sizes {
    pub urgent: usize,
    pub urgent_bytes: usize,
    pub letters: usize,
    pub notices: usize,
}

/// One member session's queue; clones share it.
#[derive(Clone)]
pub(crate) struct Outq(Arc<Shared>, Option<Question>);

#[derive(Clone, Copy)]
struct Question {
    id: u64,
    kind: &'static str,
    arrived: Instant,
}

struct Shared {
    state: Mutex<State>,
    ready: Notify,
    /// Set once the session's writer is done.
    shut: watch::Sender<bool>,
    /// Why the member is let go, once so much waits for it untaken.
    over: watch::Sender<Option<String>>,
    /// Whether the member reads an answer too large for one frame in parts
    /// (`fastctx_net::wire::Down::Part`).
    parts: bool,
    packed_control: bool,
}

#[derive(Default)]
struct State {
    /// Nothing more is taken: the session's writer is done.
    shut: bool,
    welcome: Option<Down>,
    /// The first lane's frames that are whole on their own.
    prompt: VecDeque<Queued>,
    /// The first lane's parts of large answers, and its end.
    urgent: VecDeque<Queued>,
    urgent_bytes: usize,
    /// The frames and bytes of answers that went unsent since the writer
    /// last looked, their askers no longer waiting (`ANSWER_KEPT`).
    expired: (u64, u64),
    /// `urgent_bytes`, as taken of every member's pool.
    charged: Charge,
    letters: VecDeque<Down>,
    notices: VecDeque<(Notice, Pending)>,
    /// The afoot notice taken last, drained a frame at a time before the next.
    spilled: Option<afoot::Pending>,
    afoot_bytes: usize,
    afoot_started: bool,
    initial_afoots: usize,
    afoot_ready: bool,
    overflowed: Option<String>,
    /// How many frames of the first lane went in a row.
    in_a_row: usize,
    /// How many whole frames went in a row while parts of a large answer
    /// waited: past `PROMPT_RUN`, a part goes, so it is never starved.
    prompt_run: usize,
    /// Whether letters go before notices next.
    letters_next: bool,
    /// The view the member was last given, whole or as changes, and when it
    /// was read (`Hub::view_for`'s `read`): what the next change to it is
    /// made against. Kept here, by the one queue every change to the view
    /// passes through, so that none of those who push one numbers a change
    /// past another or is lost to it (codex-8cc17361).
    view_given: Option<(Arc<Projection>, (u64, u64))>,
    /// Keep numbering even when a large change invalidates the delta base.
    view_revision: u64,
    /// The latest view the member is to be told the change to, with when it
    /// was read: one read later replaces it while it waits, so a member that
    /// reads slowly is told one change to the newest, never a row of stale
    /// ones (the push pool of `interaction-design`).
    view_target: Option<(Arc<Projection>, (u64, u64))>,
    /// Whether `Notice::View` waits among the notices.
    view_queued: bool,
}

/// A frame of the first lane: its encoded size, and for an answer its asker
/// stops waiting for, when it is no use any more.
struct Queued {
    next: Next,
    bytes: usize,
    stale_at: Option<Instant>,
    queued: Instant,
}

/// What a notice is of: a newer one of the same replaces it, or merges with
/// it.
#[derive(PartialEq, Eq)]
enum Notice {
    Replicas,
    History(TownId, String),
    Directory,
    Ledger(TownId),
    AccountRecord(fastctx_types::AccountName, String, String),
    Versions,
    Afoot(MachineName),
    Presence(MachineName),
    Numbers(MachineName),
    Forget(u64),
    Fetch(u64),
    PackageProgress(u64),
    /// A stream moved, or a checkpoint covers a scope: the latest stands.
    Assets(String),
    /// What changed in the member's view: made as it is taken, from
    /// `State::view_given` to `State::view_target`.
    View,
}

enum Pending {
    Frame(Down),
    Afoot(afoot::Pending),
    Versions(versions::Pending),
    View,
}

impl Outq {
    /// A queue for a member that reads an answer too large for one frame in
    /// parts, or not.
    pub(crate) fn new(parts: bool, packed_control: bool) -> Self {
        Self(
            Arc::new(Shared {
                state: Mutex::default(),
                ready: Notify::new(),
                shut: watch::channel(false).0,
                over: watch::channel(None).0,
                parts,
                packed_control,
            }),
            None,
        )
    }

    /// Each dispatched question has its own reply handle, even if its
    /// session ends before the reply. No global table of in-flight ids.
    pub(crate) fn for_question(&self, id: u64, question: &fastctx_net::wire::Question, arrived: Instant) -> Self {
        let kind = fastctx_net::link::question_kind(question);
        Self(self.0.clone(), Some(Question { id, kind, arrived }))
    }

    pub(crate) fn packed_control(&self) -> bool {
        self.0.packed_control
    }

    /// Whether the member reads an answer too large for one frame in parts.
    pub(crate) fn reads_parts(&self) -> bool {
        self.0.parts
    }

    /// Queues the welcome, which goes before anything else.
    pub(crate) fn welcome(&self, welcome: Down) {
        self.0.state.lock().welcome = Some(welcome);
        self.0.ready.notify_one();
    }

    /// Queues `out`; an error once the session's writer is done, or when
    /// the member left so much untaken that it is let go.
    pub(crate) fn send(&self, out: Out) -> Result<(), ()> {
        match out {
            Out::Frame(Down::Told { id, answer }) => self.answer(id, answer).map(|_| ()),
            Out::Frame(frame @ Down::Deliver { .. }) => self.enqueue(|state| {
                state.letters.push_back(frame);
                Ok(())
            }),
            Out::Frame(frame) => {
                if let Some(key) = notice(&frame) {
                    return self.enqueue(|state| state.notify(key, frame));
                }
                let bytes = fastctx_net::wire::encode(&frame).len();
                self.enqueue(|state| state.urge(Next::Frames(vec![frame]), bytes, true, None))
            }
            Out::End(reason) => self.enqueue(|state| state.urge(Next::End(reason), 0, false, None)),
        }
    }

    /// The byte count is the actual wire size including part envelopes.
    pub(crate) fn answer(&self, id: u64, answer: Result<Told, String>) -> Result<(usize, bool), ()> {
        if *self.0.shut.borrow() {
            return Err(());
        }
        let began = Instant::now();
        let kind = crate::egress::told(&answer);
        let stale_at = kind.starts_with("told/assets/").then(|| began + ANSWER_KEPT);
        let failed = answer.is_err();
        let (frames, as_made) = answers::frames(id, answer, self.0.parts, self.0.packed_control);
        if let Some(question) = self.1.filter(|asked| asked.id == id) {
            fastctx_platform::readings::timing_of("hub.control.response", question.kind)
                .record(question.arrived.elapsed());
            if failed || !as_made {
                fastctx_platform::readings::counter_of("hub.control.failed", question.kind).add(1);
            }
        }
        let whole = frames.len() == 1;
        let total = frames.iter().map(|frame| frame.bytes.len()).sum();
        fastctx_platform::readings::timing_of("hub.answer.encode", kind).record(began.elapsed());
        self.enqueue(|state| {
            for frame in frames {
                let bytes = frame.bytes.len();
                state.urge(Next::Answer(frame), bytes, whole, stale_at)?;
            }
            Ok(())
        })?;
        Ok((total, as_made))
    }

    fn enqueue(&self, put: impl FnOnce(&mut State) -> Result<(), ()>) -> Result<(), ()> {
        let (queued, overflowed) = {
            let mut state = self.0.state.lock();
            if state.shut || state.overflowed.is_some() {
                return Err(());
            }
            let queued = put(&mut state);
            (queued, state.overflowed.clone())
        };
        if let Some(why) = overflowed {
            self.0.over.send_replace(Some(why));
        }
        self.0.ready.notify_one();
        queued
    }

    /// Publishes the latest version snapshot, one frame per turn in the notice lane.
    pub(crate) fn versions(&self, snapshot: VersionSnapshot, parts: bool) -> Result<(), ()> {
        let mut state = self.0.state.lock();
        if state.shut || state.overflowed.is_some() {
            return Err(());
        }
        let pending = Pending::Versions(versions::Pending::new(snapshot, parts));
        if let Some(at) = state.notices.iter().position(|(kind, _)| *kind == Notice::Versions) {
            state.notices[at].1 = pending;
        } else if state.notices.len() < NOTICES {
            state.notices.push_back((Notice::Versions, pending));
        } else {
            let _ = state.overflow("too many pending notices".into());
            self.0.over.send_replace(state.overflowed.clone());
            self.0.ready.notify_one();
            return Err(());
        }
        self.0.ready.notify_one();
        Ok(())
    }

    /// Shares a status snapshot and only materializes a frame when its writer asks.
    pub(crate) fn afoot(
        &self,
        machine: MachineName,
        before: Option<Arc<fastctx_types::town::AfootSeen>>,
        after: Arc<fastctx_types::town::AfootSeen>,
        busy: Option<u32>,
    ) -> Result<(), ()> {
        let (result, overflowed) = {
            let mut state = self.0.state.lock();
            if state.shut || state.overflowed.is_some() {
                return Err(());
            }
            let notice = Notice::Afoot(machine.clone());
            let at = state.notices.iter().position(|(key, _)| *key == notice);
            let result = if let Some(at) = at {
                let Pending::Afoot(pending) = &mut state.notices[at].1 else { unreachable!("status snapshot") };
                pending.replace(after, busy);
                Ok(())
            } else if state.notices.len() >= NOTICES {
                state.overflow("too many pending notices".into())
            } else {
                match afoot::Pending::new(machine, before, after, busy, &mut state.afoot_bytes) {
                    Ok(mut pending) => {
                        pending.initial = !state.afoot_started;
                        state.initial_afoots += usize::from(pending.initial);
                        state.notices.push_back((notice, Pending::Afoot(pending)));
                        Ok(())
                    }
                    Err(why) => state.afoot_overflow(why),
                }
            };
            (result, state.overflowed.clone())
        };
        if let Some(why) = overflowed {
            self.0.over.send_replace(Some(why));
        }
        self.0.ready.notify_one();
        result
    }

    /// The member was given `view`, read at `read`, whole: what the changes
    /// after it are made against, numbered next. One given since and read
    /// after it is put in its place instead: a view made earlier is never
    /// numbered past a later one.
    pub(crate) fn view_given(&self, mut view: Projection, mut read: (u64, u64)) -> View {
        loop {
            let mut state = self.0.state.lock();
            // A newer projection may already be queued or waiting for the
            // reader to renew its base after an oversized delta.
            if let Some((target, at)) = &state.view_target
                && *at > read
            {
                let target = target.clone();
                read = *at;
                drop(state);
                view = Projection::clone(&target);
                continue;
            }
            if let Some((later, at)) = &state.view_given
                && *at > read
            {
                let later = later.clone();
                drop(state);
                return later.view.clone();
            }
            state.view_revision += 1;
            view.view.revision = state.view_revision;
            let current = Arc::new(view);
            let previous = state.view_given.replace((current.clone(), read));
            let covered = state.view_target.take();
            drop(state);
            drop((previous, covered));
            return current.view.clone();
        }
    }

    /// The member's view, read at `read`, is `view` now: what changed in it
    /// is told as the writer comes to it, from what the member was last
    /// given, a view read later replacing this one meanwhile. False when the
    /// member was never given a view whole to change from: it is to be told
    /// to ask for one.
    pub(crate) fn view_changed(&self, view: Projection, read: (u64, u64)) -> Result<bool, ()> {
        let (changed, overflowed) = {
            let mut state = self.0.state.lock();
            if state.shut || state.overflowed.is_some() {
                return Err(());
            }
            if state.view_given.as_ref().is_some_and(|(_, at)| *at >= read)
                || state.view_target.as_ref().is_some_and(|(_, at)| *at >= read)
            {
                return Ok(state.view_given.is_some());
            }
            let previous = state.view_target.replace((Arc::new(view), read));
            if state.view_given.is_none() {
                drop(state);
                drop(previous);
                return Ok(false);
            }
            let changed = if state.view_queued {
                Ok(true)
            } else if state.notices.len() >= NOTICES {
                state.overflow(format!("{NOTICES} notices wait for it untaken; letting it go")).map(|()| true)
            } else {
                state.notices.push_back((Notice::View, Pending::View));
                state.view_queued = true;
                Ok(true)
            };
            let overflowed = state.overflowed.clone();
            drop(state);
            drop(previous);
            (changed, overflowed)
        };
        if let Some(why) = overflowed {
            self.0.over.send_replace(Some(why));
        }
        self.0.ready.notify_one();
        changed
    }

    /// Whether the view the member was last given, or the one it is to be
    /// told of next, shows any of `accounts` or `machines`: one that changed
    /// in a way that alters what no one may see changes the views of those
    /// that showed it, and of no others (`Hub::configuration_changed_for`).
    /// With none given yet, the one being made for it may have been read
    /// before the change: it is told to ask for it again (`view_changed`).
    pub(crate) fn view_shows(
        &self,
        accounts: &std::collections::BTreeSet<fastctx_types::AccountName>,
        machines: &std::collections::BTreeSet<MachineName>,
    ) -> bool {
        let (given, target) = {
            let state = self.0.state.lock();
            let Some((given, _)) = &state.view_given else { return true };
            (given.clone(), state.view_target.as_ref().map(|(view, _)| view.clone()))
        };
        let shows = |view: &View| {
            view.directory.accounts.iter().any(|account| accounts.contains(&account.name))
                || view.directory.members.iter().any(|member| machines.contains(&member.name))
        };
        shows(&given.view) || target.is_some_and(|target| shows(&target.view))
    }

    /// Initial producers are finished; the writer acknowledges after draining their frames.
    pub(crate) fn afoot_started(&self) {
        self.0.state.lock().afoot_started = true;
        self.0.ready.notify_one();
    }

    /// Pop and prepare on one worker, releasing the queue before encoding.
    /// Idle connections do not reserve a worker to await the next frame.
    pub(crate) async fn next<T: Send + 'static>(
        &self,
        prepare: impl Fn(&Self, Next) -> Result<T, String> + Clone + Send + 'static,
    ) -> Result<Option<T>, String> {
        loop {
            let ready = self.0.ready.notified();
            let idle = self.0.state.try_lock().is_some_and(|s| {
                !s.shut
                    && s.welcome.is_none()
                    && s.overflowed.is_none()
                    && !(s.afoot_started && s.initial_afoots == 0 && !s.afoot_ready)
                    && s.prompt.is_empty()
                    && s.urgent.is_empty()
                    && s.letters.is_empty()
                    && s.notices.is_empty()
                    && s.spilled.is_none()
            });
            if !idle {
                let (queue, make) = (self.clone(), prepare.clone());
                let waiting = Instant::now();
                let result = fastctx_platform::task::spawn_blocking(move || {
                    fastctx_platform::readings::timing("hub.control.output_thread").record(waiting.elapsed());
                    queue.take().map(|next| make(&queue, next)).transpose()
                })
                .await
                .map_err(|error| format!("preparing outgoing frames: {error}"))??;
                if result.is_some() || *self.0.shut.borrow() {
                    return Ok(result);
                }
            }
            ready.await;
        }
    }

    /// The session's writer is done: nothing more is taken, and whoever
    /// waits for the session to end hears it.
    pub(crate) fn shut(&self) {
        let old = std::mem::replace(&mut *self.0.state.lock(), State { shut: true, ..State::default() });
        drop(old);
        self.0.shut.send_replace(true);
        self.0.ready.notify_waiters();
    }

    /// The frames and bytes of answers that went unsent since the last look,
    /// their askers having stopped waiting for them.
    pub(crate) fn expired(&self) -> (u64, u64) {
        std::mem::take(&mut self.0.state.lock().expired)
    }

    /// How much waits in it now.
    pub(crate) fn sizes(&self) -> Sizes {
        let state = self.0.state.lock();
        Sizes {
            urgent: state.prompt.len() + state.urgent.len(),
            urgent_bytes: state.urgent_bytes,
            letters: state.letters.len(),
            notices: state.notices.len() + usize::from(state.spilled.is_some()),
        }
    }

    /// Resolves, with why, once so much waits for the member untaken that it
    /// is let go: the writer stops a write under way then, however long that
    /// would still take.
    pub(crate) async fn overflowed(&self) -> String {
        let mut over = self.0.over.subscribe();
        let why = over.wait_for(Option::is_some).await.ok().map(|why| why.clone().unwrap_or_default());
        match why {
            Some(why) => why,
            // The queue outlives its writer, which is all that waits on this.
            None => std::future::pending().await,
        }
    }

    /// Identifies this connection while a clone keeps its queue alive.
    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    /// Resolves once the queue is shut.
    pub(crate) async fn closed(&self) {
        let mut shut = self.0.shut.subscribe();
        let _ = shut.wait_for(|shut| *shut).await;
    }
}

/// Counts a frame of an answer of `kind` let go unsent, and its `bytes`
/// (`hub.expired.*`, `hub.expired_bytes.*`).
fn expired(kind: &str, bytes: usize) {
    fastctx_platform::readings::counter_of("hub.expired", kind).add(1);
    fastctx_platform::readings::counter_of("hub.expired_bytes", kind).add(bytes as u64);
}

/// How many whole frames of the first lane go in a row before a waiting part
/// of a large answer.
const PROMPT_RUN: usize = 16;

impl State {
    /// The first lane's next frame that is still of use: whole ones first, a
    /// part after every `PROMPT_RUN` of them.
    fn first_lane(&mut self) -> Option<Queued> {
        loop {
            let next = self.first_queued()?;
            if next.stale_at.is_none_or(|at| Instant::now() < at) {
                return Some(next);
            }
            self.expire(next);
        }
    }

    fn first_queued(&mut self) -> Option<Queued> {
        if self.prompt_run >= PROMPT_RUN
            && let Some(part) = self.urgent.pop_front()
        {
            self.prompt_run = 0;
            return Some(part);
        }
        if let Some(whole) = self.prompt.pop_front() {
            self.prompt_run += 1;
            return Some(whole);
        }
        self.prompt_run = 0;
        self.urgent.pop_front()
    }

    /// Parts of one reply are queued atomically, so its remaining parts
    /// are adjacent. Expiring a batch visits each discarded byte once.
    fn expire(&mut self, mut gone: Queued) {
        loop {
            self.release(gone.bytes);
            self.expired.0 += 1;
            self.expired.1 += gone.bytes as u64;
            let Next::Answer(answer) = gone.next else { return };
            expired(answer.kind, gone.bytes);
            if answer.last
                || !self
                    .urgent
                    .front()
                    .is_some_and(|queued| matches!(&queued.next, Next::Answer(next) if next.id==answer.id))
            {
                break;
            }
            gone = self.urgent.pop_front().expect("checked the next part");
        }
    }

    /// `bytes` of the first lane left it.
    fn release(&mut self, bytes: usize) {
        self.urgent_bytes -= bytes;
        self.charged.0 -= bytes;
        pool().give(bytes);
    }

    fn overflow(&mut self, why: String) -> Result<(), ()> {
        self.overflowed = Some(why);
        Err(())
    }

    fn urge(&mut self, next: Next, bytes: usize, whole: bool, stale_at: Option<Instant>) -> Result<(), ()> {
        let waiting = self.prompt.len() + self.urgent.len();
        if waiting >= URGENT || self.urgent_bytes + bytes > URGENT_BYTES {
            let why = format!(
                "{waiting} frames of {} bytes wait for it untaken, as many as {URGENT} or {URGENT_BYTES} bytes; letting it go",
                self.urgent_bytes
            );
            return self.overflow(why);
        }
        if !pool().take(bytes) {
            let why = format!(
                "what waits for every member takes as much as the hub keeps for them, {} bytes; letting it go",
                pool().bytes
            );
            return self.overflow(why);
        }
        self.charged.0 += bytes;
        self.urgent_bytes += bytes;
        let queued = Queued { next, bytes, stale_at, queued: Instant::now() };
        if whole {
            self.prompt.push_back(queued)
        } else {
            self.urgent.push_back(queued)
        }
        Ok(())
    }

    fn notify(&mut self, notice: Notice, frame: Down) -> Result<(), ()> {
        let at = self.notices.iter().position(|(kept, _)| *kept == notice);
        if at.is_none() && self.notices.len() >= NOTICES {
            return self.overflow(format!("{NOTICES} notices wait for it untaken; letting it go"));
        }
        if matches!(frame, Down::Afoot { .. }) {
            return self.overflow("status changes must retain their owning snapshots".into());
        }
        match at {
            Some(at) if older_presence(&self.notices[at].1, &frame) => {}
            Some(at) => self.notices[at].1 = Pending::Frame(frame),
            None => self.notices.push_back((notice, Pending::Frame(frame))),
        }
        Ok(())
    }

    fn afoot_overflow(&mut self, why: &str) -> Result<(), ()> {
        self.overflow(format!("{why}: {} bytes charged, limit {}; letting it go", self.afoot_bytes, afoot::LIMIT))
    }
}

/// Whether `frame` tells of a presence counted before the one `kept` tells of.
fn older_presence(kept: &Pending, frame: &Down) -> bool {
    matches!(
        (kept, frame),
        (Pending::Frame(Down::Presence { rev: kept, .. }), Down::Presence { rev, .. })
            | (Pending::Frame(Down::Numbers { rev: kept, .. }), Down::Numbers { rev, .. }) if rev < kept
    )
}

/// The notice `frame` is, when it is one.
fn notice(frame: &Down) -> Option<Notice> {
    Some(match frame {
        Down::DirectoryChanged => Notice::Directory,
        Down::ReplicasChanged => Notice::Replicas,
        Down::HistoryChanged { town, name, .. } => Notice::History(town.clone(), name.clone()),
        Down::LedgerChanged { town } => Notice::Ledger(town.clone()),
        Down::AccountRecordChanged { changed } => {
            Notice::AccountRecord(changed.account.clone(), changed.metadata.kind.clone(), changed.metadata.key.clone())
        }
        Down::Versions { .. } => Notice::Versions,
        Down::Afoot { machine, .. } => Notice::Afoot(machine.clone()),
        Down::Presence { machine, .. } => Notice::Presence(machine.clone()),
        Down::Numbers { machine, .. } => Notice::Numbers(machine.clone()),
        Down::Forget { forgetting } => Notice::Forget(forgetting.id),
        Down::Fetch { fetch } => Notice::Fetch(fetch.id),
        Down::FetchCancelled { id } => Notice::Fetch(*id),
        Down::PackageProgress { id, .. } => Notice::PackageProgress(*id),
        Down::Assets { push } => match push {
            fastctx_types::assets::Push::Moved { scope, stream, .. } => {
                Notice::Assets(format!("moved\0{scope}\0{stream}"))
            }
            fastctx_types::assets::Push::Checkpointed { checkpoint } => {
                Notice::Assets(format!("checkpointed\0{}", checkpoint.scope))
            }
            fastctx_types::assets::Push::Revoked { scope } => Notice::Assets(format!("revoked\0{scope}")),
            fastctx_types::assets::Push::Fact { .. } => return None,
        },
        _ => return None,
    })
}
