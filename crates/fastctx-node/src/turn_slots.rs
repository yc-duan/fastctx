//! How many turns one agent login runs at once (`world-usage.md`, 一个登录
//! 同时开几轮).
//!
//! A login shared by many meets the vendor's rate limits long before its
//! quota. So there is no limit at first; a turn the vendor refused for too
//! many requests halves it to half of what ran then, at most once a minute,
//! and each turn that ends well widens it again, by one each time as many
//! turns as it allows have ended, as congestion control does; an hour
//! without a refusal takes it away. A quota used up is no refusal of that
//! kind and tightens nothing. The owner may set a hard limit, with the
//! login's assistances. A turn past the limit waits, its words kept: the
//! owner's first, then the assisted accounts' one account after another,
//! and its conversation tells how many wait ahead. Only turns the World
//! starts wait; those someone starts in a host's own window count as
//! running all the same.
//!
//! A colleague's turn waits in two lines before its login's, both of the
//! conversation that asked for it (`world-colleagues.md`, 同事从哪里来、能去
//! 哪里): its callee's, where as many of that callee's colleagues work at once
//! for one conversation as the account's settings say, and its asker's, where
//! as many of all the colleagues that conversation asked for work at once as
//! they say for them all. One past either waits for one of them to end, as
//! its words wait. Each machine counts the colleagues that live on it.

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fastctx_types::ResidentId;
use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::collab::AtOnce;
use fastctx_types::residents::{About, Activity, Landed, Origin};
use fastctx_types::session::{TurnEnd, TurnHow};
use serde_json::Value;

use crate::Node;

/// One burst of refusals halves the limit once.
const HALVING_AT_MOST: Duration = Duration::from_secs(60);
/// How long without a refusal before the limit is taken away.
const CALM: Duration = Duration::from_secs(60 * 60);
/// How long a waiting turn keeps its place without asking again: the
/// retries of its words ask every few seconds, so one that stopped asking
/// has gone another way.
const ASKING: Duration = Duration::from_secs(30);
/// How long a turn let through counts as running before its host says it
/// began.
const STARTING: Duration = Duration::from_secs(120);

mod background;
pub(crate) use background::{Reservation, reserve};

#[derive(Default)]
pub(crate) struct Slots(Mutex<HashMap<String, Login>>);

#[derive(Default)]
struct Login {
    /// Background tasks hold the same login without a conversation ID.
    background: usize,
    /// The limit the vendor's refusals set, widened since; none is none.
    found: Option<f64>,
    halved: Option<Instant>,
    /// The turns waiting, in the order they came.
    waiting: Vec<Waiting>,
    /// Turns let through whose host has not said yet that they began.
    starting: Vec<(ResidentId, Instant)>,
    /// The assisted account whose turn went last.
    last: Option<HubAccount>,
}

struct Waiting {
    id: ResidentId,
    /// The account it works for when the login only assists it; none for
    /// the owner's turns.
    assisted: Option<HubAccount>,
    asked: Instant,
}

/// Why a control that starts a turn waits: its login or its callee runs as
/// many turns at once as it may, or its machine has no room for one more.
/// It is done once one of them ends, as words are delivered (`control_queue`).
pub(crate) const FULL: &str =
    "its agent login, its callee or its machine runs as many turns at once as it may; it is done once one of them ends";

/// The failure a control that would start a turn now gives, to wait in its
/// conversation's queue of controls for a turn of its login.
pub(crate) fn full() -> fastctx_types::ipc::Failure {
    fastctx_types::ipc::Failure::host_unavailable(FULL)
}

/// A turn waiting its place, with how many wait ahead of it.
pub(crate) struct Queued {
    pub ahead: u32,
    pub line: Line,
}

/// The line a turn waits in.
pub(crate) enum Line {
    Login,
    /// Its callee's, which lets this many at work at once for the
    /// conversation that asked.
    Callee(u32),
    /// Its asker's, which has this many colleagues at work at once.
    Asker(u32),
}

/// Which of a colleague's own lines one is.
#[derive(Clone, Copy)]
enum Which {
    Callee,
    Asker,
}

impl Which {
    fn line(self, most: u32) -> Line {
        match self {
            Which::Callee => Line::Callee(most),
            Which::Asker => Line::Asker(most),
        }
    }
}

impl Queued {
    pub(crate) fn landed(&self) -> Landed {
        let ahead = self.ahead;
        let why = match self.line {
            Line::Callee(most) => {
                format!(
                    "its callee works on at most {most} at once for the conversation that asked; {ahead} wait ahead of it"
                )
            }
            Line::Asker(most) => format!(
                "the conversation that asked has at most {most} colleagues at work at once; {ahead} wait ahead of it"
            ),
            Line::Login => format!("its agent login runs as many turns at once as it may; {ahead} wait ahead of it"),
        };
        Landed::Waiting { why: Some(why), answered: true }
    }
}

/// Each agent's default login here, written out.
struct Defaults {
    codex: PathBuf,
    claude: Option<PathBuf>,
}

impl Defaults {
    fn of(node: &Node) -> Self {
        Self { codex: node.codex.default().config_home().to_path_buf(), claude: crate::usage::claude_default() }
    }

    /// The login a conversation runs in, by its agent and directory.
    fn login(&self, about: &About) -> Option<(String, PathBuf)> {
        let agent = about.host.agent.as_str();
        let dir = match (&about.home, agent) {
            (Some(home), _) => home.clone(),
            (None, "codex") => self.codex.clone(),
            (None, "claude") => self.claude.clone()?,
            _ => return None,
        };
        Some((format!("{agent}-{}", crate::homes::key(&dir)), dir))
    }
}

/// Whether `id`, about to start a turn in its login, may start it now; else
/// its place in the line, kept while it asks again. A turn let through and
/// not begun yet is let through again.
pub(crate) fn admit(node: &Arc<Node>, id: &ResidentId, about: &About) -> Result<(), Queued> {
    let defaults = Defaults::of(node);
    let Some((key, dir)) = defaults.login(about) else { return Ok(()) };
    let hard = hard(node, &about.host.agent, &dir, &defaults);
    let assisted = assisted(node, about);
    let lines = colleague_lines(node, about);
    let now = Instant::now();
    let mut slots = node.turn_slots.0.lock();
    // Its own lines first, where only the colleagues one conversation asked
    // for wait: its callee's, then its asker's.
    let mut others = Vec::new();
    for (most, line_key, which) in &lines {
        let running = working(node, &slots, Some(id), line_key);
        let line = slots.entry(line_key.clone()).or_default();
        line.prune(now, &running);
        match most {
            Some(most) if !line.starting.iter().any(|(starting, _)| starting == id) => {
                let arrived = line.wait(id, None, now);
                let order = line.order();
                let place = order.iter().position(|waiting| waiting == id).expect("it waits in line");
                let free = (*most as usize).saturating_sub(running.len() + line.starting.len());
                if place >= free {
                    drop(slots);
                    if arrived {
                        node.residents.pending_changed(id);
                    }
                    return Err(Queued { ahead: place as u32, line: which.line(*most) });
                }
                others.extend(order.into_iter().take(free).filter(|waiting| waiting != id));
            }
            Some(_) => {}
            None => line.leave(id),
        }
    }
    let own: Vec<&String> = lines.iter().map(|(_, key, _)| key).collect();
    // Who runs is read under this lock: a turn let through counts as
    // starting until its host says it began, and as running from then, so
    // read before it, a turn could pass from one to the other unseen by both.
    let mut running = running(node, &key, &defaults, Some(id));
    let login = slots.entry(key).or_default();
    login.unqueued(&mut running);
    login.prune(now, &running);
    if login.starting.iter().any(|(starting, _)| starting == id) {
        went(&mut slots, &own, id, now);
        drop(slots);
        wake(node, others);
        return Ok(());
    }
    let Some(limit) = login.limit(hard) else {
        login.leave(id);
        went(&mut slots, &own, id, now);
        drop(slots);
        wake(node, others);
        return Ok(());
    };
    let arrived = login.wait(id, assisted, now);
    let order = login.order();
    let place = order.iter().position(|waiting| waiting == id).expect("it waits in line");
    let free = (limit as usize).saturating_sub(running.len() + login.starting.len() + login.background);
    if place >= free {
        drop(slots);
        if arrived {
            node.residents.pending_changed(id);
        }
        return Err(Queued { ahead: place as u32, line: Line::Login });
    }
    // Its login has room for it: those ahead of it within the room go too,
    // once they ask again.
    others.extend(order.into_iter().take(free).filter(|waiting| waiting != id));
    login.go(id, now);
    went(&mut slots, &own, id, now);
    drop(slots);
    wake(node, others);
    Ok(())
}

/// `id` went: out of its own lines, counted in each until its host says its
/// turn began.
fn went(slots: &mut HashMap<String, Login>, own: &[&String], id: &ResidentId, now: Instant) {
    for key in own {
        if let Some(line) = slots.get_mut(*key) {
            line.go(id, now);
        }
    }
}

/// A colleague's own lines, by the account it works for and the conversation
/// that asked for it: its callee's, by the callee's name, then its asker's.
/// None for a conversation no one asked for.
fn own_lines(about: &About) -> Vec<(String, Which)> {
    let Origin::Colleague { asked_by, .. } = &about.origin else { return Vec::new() };
    let whose = match &about.acting {
        Acting::Accounts { accounts } => {
            match accounts.first().map(|account| format!("{}/{}", account.hub, account.account)) {
                Some(whose) => whose,
                None => return Vec::new(),
            }
        }
        Acting::Here => "here".to_string(),
    };
    let asker = format!("{}@{}", asked_by.resident, asked_by.machine);
    let callee = about.callee.as_deref().map(|name| (format!("{CALLEE}{whose} {name} for {asker}"), Which::Callee));
    callee.into_iter().chain([(format!("{ASKER}{whose} {asker}"), Which::Asker)]).collect()
}

/// A colleague's own lines, each with the most it lets work at once as its
/// account's settings say now.
fn colleague_lines(node: &Node, about: &About) -> Vec<(Option<u32>, String, Which)> {
    own_lines(about)
        .into_iter()
        .map(|(key, which)| {
            let most = match which {
                Which::Callee => most(node, about),
                Which::Asker => in_all(node, about),
            };
            (most, key, which)
        })
        .collect()
}

/// The colleagues of the line `key` at work now, but `except`: those running
/// a turn that wait in no line. A colleague is busy from its birth, before
/// its first turn is let go, so one that waits, in this line or in another
/// of its own, is not at work yet.
fn working(node: &Node, slots: &HashMap<String, Login>, except: Option<&ResidentId>, key: &str) -> Vec<ResidentId> {
    let mut running = running_where(node, except, |about| own_lines(about).iter().any(|(own, _)| own == key));
    running.retain(|other| {
        !slots.iter().any(|(line, held)| own_line(line) && held.waiting.iter().any(|waiting| waiting.id == *other))
    });
    running
}

/// What a callee's line is named by, before whose and which callee it is,
/// and an asker's, before whose and which conversation.
const CALLEE: &str = "callee ";
const ASKER: &str = "asker ";

/// Whether a line is one of a colleague's own, not a login's.
fn own_line(key: &str) -> bool {
    key.starts_with(CALLEE) || key.starts_with(ASKER)
}

/// The settings of model collaboration of the account `about` works for.
fn settings(node: &Node, about: &About) -> Option<fastctx_types::collab::Collab> {
    let Acting::Accounts { accounts } = &about.acting else { return None };
    let account = accounts.first()?;
    node.links()
        .iter()
        .filter(|link| link.membership().id == account.hub)
        .find_map(|link| link.view().account(&account.account).and_then(|found| found.collab.clone()))
}

/// How many of all the colleagues one conversation asked for may be at work
/// at once, as the account's settings say now; the default where they say
/// nothing.
fn in_all(node: &Node, about: &About) -> Option<u32> {
    AtOnce::most_in_all(settings(node, about).and_then(|collab| collab.at_once))
}

/// How many of the colleagues of `about`'s callee may be at work at once,
/// as its account's settings say now; the default where they say nothing,
/// as when the callee is no longer set.
fn most(node: &Node, about: &About) -> Option<u32> {
    let said = about.callee.as_deref().and_then(|name| {
        settings(node, about)
            .and_then(|collab| collab.callees.into_iter().find(|callee| callee.name == name))
            .and_then(|callee| callee.at_once)
    });
    AtOnce::most(said)
}

/// Snapshot all queues once for a directory read. Computing positions for
/// each row separately would repeatedly sort and walk the same lines.
pub(crate) fn queued(node: &Node) -> std::collections::HashSet<ResidentId> {
    let now = Instant::now();
    let ids: Vec<_> = node
        .turn_slots
        .0
        .lock()
        .values()
        .flat_map(|line| &line.waiting)
        .filter(|w| now.saturating_duration_since(w.asked) < ASKING)
        .map(|w| w.id.clone())
        .collect();
    ids.into_iter().collect()
}

/// How many turns wait ahead of `id`'s, while it waits for one, and whether
/// it waits in a line of its own, its callee's or its asker's, rather than
/// its login's.
pub(crate) fn ahead(node: &Node, id: &ResidentId) -> Option<(u32, bool)> {
    let slots = node.turn_slots.0.lock();
    // A turn its own lines hold back waits there, though its login's may
    // hold a place of its from before; one past its callee's line waits in
    // its asker's, while its place in its callee's is within the room there.
    let mut lines: Vec<_> = slots.iter().collect();
    lines.sort_by_key(|(key, _)| {
        if key.starts_with(ASKER) {
            0
        } else if key.starts_with(CALLEE) {
            1
        } else {
            2
        }
    });
    lines.into_iter().find_map(|(key, line)| {
        line.waiting.iter().any(|waiting| waiting.id == *id).then(|| {
            let place = line.order().iter().position(|waiting| waiting == id).expect("it waits in line");
            (place as u32, own_line(key))
        })
    })
}

/// The turn of `about`'s login let through for `id` never began, nothing
/// asked of its host: its place goes to the next (`ended`).
pub(crate) fn unstarted(node: &Arc<Node>, id: &ResidentId, about: &About) {
    let end = TurnEnd {
        how: TurnHow::Interrupted,
        reason: Some("its first session was not started".to_string()),
        error: None,
        duration_ms: None,
        facts: None,
        last_message: None,
    };
    ended(node, id, about, &end);
}

/// A turn of `about`'s login ended: the vendor's refusal tightens the
/// limit, a turn that ended well widens it, and the turns that now have room
/// are woken.
pub(crate) fn ended(node: &Arc<Node>, id: &ResidentId, about: &About, end: &TurnEnd) {
    let defaults = Defaults::of(node);
    let Some((key, dir)) = defaults.login(about) else { return };
    let refused = refused_for_rate(node, about, &dir, end);
    let hard = hard(node, &about.host.agent, &dir, &defaults);
    let lines = colleague_lines(node, about);
    let now = Instant::now();
    let mut slots = node.turn_slots.0.lock();
    // Its own lines let the next go.
    let mut next = Vec::new();
    for (most, line_key, _) in &lines {
        if !slots.contains_key(line_key) {
            continue;
        }
        let running = working(node, &slots, None, line_key);
        let line = slots.get_mut(line_key).expect("it is there");
        line.starting.retain(|(starting, _)| starting != id);
        line.prune(now, &running);
        let room = most.map_or(usize::MAX, |most| (most as usize).saturating_sub(running.len() + line.starting.len()));
        next.extend(line.order().into_iter().take(room));
        if line.waiting.is_empty() && line.starting.is_empty() {
            slots.remove(line_key);
        }
    }
    if !refused && !slots.contains_key(&key) {
        drop(slots);
        wake(node, next);
        return;
    }
    let mut running = running(node, &key, &defaults, None);
    let login = slots.entry(key.clone()).or_default();
    login.unqueued(&mut running);
    login.starting.retain(|(starting, _)| starting != id);
    login.feedback(node, &key, running.len() + login.background + 1, refused, end.how == TurnHow::Completed, now);
    login.prune(now, &running);
    let room = login.limit(hard).map_or(usize::MAX, |limit| {
        (limit as usize).saturating_sub(running.len() + login.starting.len() + login.background)
    });
    next.extend(login.order().into_iter().take(room));
    if login.background == 0 && login.waiting.is_empty() && login.found.is_none() && login.starting.is_empty() {
        slots.remove(&key);
    }
    drop(slots);
    wake(node, next);
}

impl Login {
    /// Account for ordinary and background turns against one congestion window.
    fn feedback(&mut self, node: &Node, key: &str, active: usize, refused: bool, completed: bool, now: Instant) {
        if refused {
            if self.halved.is_none_or(|at| now.duration_since(at) >= HALVING_AT_MOST) {
                self.halve(active, now);
                node.log.line(format_args!(
                    "the vendor refused a turn of {key} for too many requests: at most {} at once now",
                    self.shown()
                ));
            }
        } else if completed && let Some(found) = self.found {
            if self.halved.is_none_or(|at| now.duration_since(at) >= CALM) {
                self.found = None;
                node.log.line(format_args!("{key} had no refusal for an hour: no limit on its turns at once again"));
            } else {
                self.found = Some(found + 1.0 / found);
            }
        }
    }

    /// The most turns at once: the lower of the one found and the owner's.
    fn limit(&self, hard: Option<u32>) -> Option<u32> {
        let found = self.found.map(|found| found.floor().max(1.0) as u32);
        match (found, hard) {
            (Some(found), Some(hard)) => Some(found.min(hard)),
            (found, hard) => found.or(hard),
        }
    }

    fn shown(&self) -> u32 {
        self.found.map_or(0, |found| found.floor().max(1.0) as u32)
    }

    /// Halves the limit to half of the `ran` turns running when the vendor
    /// refused, or of the limit when that was lower.
    fn halve(&mut self, ran: usize, now: Instant) {
        let before = self.found.map_or(ran as f64, |found| found.min(ran as f64));
        self.found = Some((before / 2.0).floor().max(1.0));
        self.halved = Some(now);
    }

    /// Refreshing a place must not wake directory readers on every retry.
    fn wait(&mut self, id: &ResidentId, assisted: Option<HubAccount>, now: Instant) -> bool {
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.id == *id) {
            waiting.asked = now;
            waiting.assisted = assisted;
            return false;
        }
        self.waiting.push(Waiting { id: id.clone(), assisted, asked: now });
        true
    }

    fn leave(&mut self, id: &ResidentId) {
        self.waiting.retain(|waiting| waiting.id != *id);
    }

    /// `id` goes: out of the line, counted as running until its host says
    /// so, and the next assisted account's turn is after its account's.
    fn go(&mut self, id: &ResidentId, now: Instant) {
        if let Some(at) = self.waiting.iter().position(|waiting| waiting.id == *id) {
            let gone = self.waiting.remove(at);
            if gone.assisted.is_some() {
                self.last = gone.assisted;
            }
        }
        self.starting.push((id.clone(), now));
    }

    /// Lets go of turns that stopped asking, and of turns let through that
    /// run now or never began.
    /// Leaves out of `running` the conversations that wait in this line: a
    /// colleague is busy from its birth, before its first turn is let go.
    fn unqueued(&self, running: &mut Vec<ResidentId>) {
        running.retain(|other| !self.waiting.iter().any(|waiting| waiting.id == *other));
    }

    fn prune(&mut self, now: Instant, running: &[ResidentId]) {
        self.waiting.retain(|waiting| now.duration_since(waiting.asked) < ASKING);
        self.starting.retain(|(id, at)| !running.contains(id) && now.duration_since(*at) < STARTING);
    }

    /// The waiting turns in the order they go: the owner's as they came,
    /// then the assisted accounts' one account after another, beginning
    /// after the account that went last, each account's as they came.
    fn order(&self) -> Vec<ResidentId> {
        let mut order: Vec<ResidentId> = self
            .waiting
            .iter()
            .filter(|waiting| waiting.assisted.is_none())
            .map(|waiting| waiting.id.clone())
            .collect();
        let mut accounts: Vec<&HubAccount> =
            self.waiting.iter().filter_map(|waiting| waiting.assisted.as_ref()).collect();
        accounts.sort();
        accounts.dedup();
        if let Some(last) = &self.last {
            let after = accounts.iter().position(|account| *account > last).unwrap_or(0);
            accounts.rotate_left(after);
        }
        let mut lines: Vec<std::collections::VecDeque<ResidentId>> = accounts
            .iter()
            .map(|account| {
                self.waiting
                    .iter()
                    .filter(|waiting| waiting.assisted.as_ref() == Some(*account))
                    .map(|waiting| waiting.id.clone())
                    .collect()
            })
            .collect();
        while lines.iter().any(|line| !line.is_empty()) {
            for line in &mut lines {
                order.extend(line.pop_front());
            }
        }
        order
    }
}

/// The conversations of the login `key` running a turn now, but `except`.
fn running(node: &Node, key: &str, defaults: &Defaults, except: Option<&ResidentId>) -> Vec<ResidentId> {
    running_where(node, except, |about| defaults.login(about).is_some_and(|(login, _)| login == key))
}

/// The conversations `of` takes running a turn now, but `except`.
fn running_where(node: &Node, except: Option<&ResidentId>, of: impl Fn(&About) -> bool) -> Vec<ResidentId> {
    node.residents
        .everyone()
        .filter(|record| record.removed.is_none() && except != Some(&record.id))
        .filter(|record| record.now.as_ref().is_some_and(|now| now.turn.is_some() || now.activity == Activity::Busy))
        .filter(|record| of(&record.about))
        .map(|record| record.id)
        .collect()
}

/// The account a conversation works for when its login only assists it.
fn assisted(node: &Node, about: &About) -> Option<HubAccount> {
    let fastctx_types::access::Acting::Accounts { accounts } = &about.acting else { return None };
    crate::assists::assisting(node, &about.acting).then(|| accounts.first().cloned()).flatten()
}

/// The owner's limit on the login `dir`: the lowest any live assistance of
/// it carries, as each hub keeps them.
fn hard(node: &Node, agent: &fastctx_types::AgentName, dir: &std::path::Path, defaults: &Defaults) -> Option<u32> {
    let now = jiff::Timestamp::now();
    let default = match agent.as_str() {
        "codex" => Some(defaults.codex.as_path()),
        "claude" => defaults.claude.as_deref(),
        _ => None,
    };
    node.links()
        .iter()
        .filter_map(|link| {
            let view = link.view();
            let here = view.me().map(|member| member.name.clone())?;
            view.directory
                .assists
                .iter()
                .filter(|assist| assist.machine == here && &assist.agent == agent && assist.live(now))
                .filter(|assist| {
                    let home = assist.home.as_deref().or(default);
                    home.is_some_and(|home| crate::homes::same_dir(home, dir))
                })
                .filter_map(|assist| assist.turns.map(u32::from))
                .min()
        })
        .min()
}

/// Whether the vendor refused the turn for too many requests: Codex says so
/// when its retries of a 429 ran out; Claude Code says `rate_limit` of that
/// and of a quota used up alike, so a refusal while the login's windows
/// were last read below full.
fn refused_for_rate(node: &Node, about: &About, dir: &std::path::Path, end: &TurnEnd) -> bool {
    if end.how == TurnHow::Completed {
        return false;
    }
    let Some(error) = &end.error else { return false };
    match about.host.agent.as_str() {
        "codex" => {
            error
                .get("codexErrorInfo")
                .or_else(|| error.pointer("/data/codexErrorInfo"))
                .and_then(|info| info.get("responseTooManyFailedAttempts"))
                .and_then(|attempts| attempts.get("httpStatusCode"))
                .and_then(Value::as_u64)
                == Some(429)
        }
        "claude" => {
            error.get("category").and_then(Value::as_str) == Some("rate_limit") && !used_up(node, "claude", dir)
        }
        _ => false,
    }
}

/// Whether a window of the login was full when last read, and has not
/// started again since.
fn used_up(node: &Node, agent: &str, dir: &std::path::Path) -> bool {
    let now = jiff::Timestamp::now();
    crate::usage::last_limits(node, agent, dir).is_some_and(|limits| {
        limits
            .windows
            .iter()
            .any(|window| window.used_tenths >= 1000 && window.resets_at.is_none_or(|resets| resets > now))
    })
}

/// Has the words of each of `ids` asked again now.
fn wake(node: &Arc<Node>, ids: Vec<ResidentId>) {
    for id in ids {
        crate::lifecycle::retry::kick(node, &id);
        crate::lifecycle::retry::changed(node, &id);
    }
}
