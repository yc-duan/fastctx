//! How the hub paces the background sync it relays between machines
//! (`design-3`, 4.3): the transfers an asset sync asks of a machine and the
//! hub passes on, never what someone waits for — a page, a picture, a file —
//! nor the control connections. Control comes first, then what someone waits
//! for, then background sync, whether or not a rate is set.
//!
//! With a rate the super administrator set (`HubFile::background_rate`, none
//! by default), as many background transfers pass at once as the rate gives
//! each `LEAST`; their places are shared by account and then by device, the
//! rest waiting their turn for `ADMIT_WAIT` and refused as busy after it,
//! which the asking machine takes as "later" and asks again in its next
//! pass. A place is held while bytes move: a transfer that passed `QUANTUM`
//! while others wait, or that passed nothing for `IDLE` (a machine keeps a
//! line open a while for its next exchange), gives its place back, and its
//! next bytes wait their turn for a moment. What they pass together keeps to
//! the rate.
//!
//! Without a rate, how many pass at once follows how the hub's control
//! connections fare: halved when many members' calls and answers wait to be
//! written, grown back a little at a time once they do not.

use fastctx_platform::sync::Mutex;
use fastctx_types::{AccountName, MachineName};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

/// What each background transfer passing at once is given at least, in
/// bytes a second: what the transfers' own time limits leave room for.
const LEAST: u64 = 32 * 1024;
/// How long a background transfer waits its turn before it is refused as
/// busy.
const ADMIT_WAIT: Duration = Duration::from_secs(20);
/// How much a background transfer passes before it gives its place to one
/// waiting, for at most `YIELD_WAIT`.
const QUANTUM: u64 = 4 * 1024 * 1024;
const YIELD_WAIT: Duration = Duration::from_secs(5);
/// How long a transfer passes nothing before it gives its place back, and
/// how often that is looked at.
const IDLE: Duration = Duration::from_secs(10);
const IDLE_LOOK: Duration = Duration::from_secs(2);
/// How many background transfers pass at once without a rate: at most, at
/// least, and how often that is looked at again.
const AUTO_MOST: usize = 1024;
const AUTO_LEAST: usize = 8;
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How many members with calls or answers waiting to be written make the
/// hub's control connections count as pressed, each with at least
/// `URGENT_WAITING` of them.
const PRESSED_MEMBERS: usize = 4;
const URGENT_WAITING: usize = 8;

/// Why a background transfer was not let pass.
pub(crate) const BUSY: &str = "the hub is busy with background sync; ask again later";

#[derive(Default)]
struct Passing {
    /// The transfers passing now, by account then device.
    by: BTreeMap<AccountName, BTreeMap<MachineName, usize>>,
    total: usize,
}

impl Passing {
    fn of_account(&self, account: &AccountName) -> usize {
        self.by.get(account).map_or(0, |devices| devices.values().sum())
    }
    fn of_device(&self, account: &AccountName, device: &MachineName) -> usize {
        self.by.get(account).and_then(|devices| devices.get(device)).copied().unwrap_or(0)
    }
    fn add(&mut self, account: &AccountName, device: &MachineName) {
        *self.by.entry(account.clone()).or_default().entry(device.clone()).or_default() += 1;
        self.total += 1;
    }
    fn remove(&mut self, account: &AccountName, device: &MachineName) {
        if let Some(devices) = self.by.get_mut(account) {
            if let Some(count) = devices.get_mut(device) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    devices.remove(device);
                }
            }
            if devices.is_empty() {
                self.by.remove(account);
            }
        }
        self.total = self.total.saturating_sub(1);
    }
}

struct State {
    rate: Option<u64>,
    /// How many pass at once without a rate.
    auto: usize,
    passing: Passing,
    /// Those waiting their turn, in the order they came.
    waiting: Vec<(u64, AccountName, MachineName)>,
    next: u64,
    /// When the rate lets the next byte pass.
    free_at: Instant,
    /// When the number without a rate was last halved.
    halved: Option<Instant>,
}

impl State {
    fn cap(&self) -> usize {
        match self.rate {
            Some(rate) => usize::try_from((rate / LEAST).max(1)).unwrap_or(usize::MAX),
            None => self.auto,
        }
    }

    /// Whether the waiter `ticket` goes next: a place is free, and of those
    /// waiting none is of an account passing fewer, nor of a device of its
    /// account passing fewer, nor came before it alike.
    fn turn(&self, ticket: u64) -> bool {
        if self.passing.total >= self.cap() {
            return false;
        }
        let rank = |(at, account, device): &(u64, AccountName, MachineName)| {
            (self.passing.of_account(account), self.passing.of_device(account, device), *at)
        };
        self.waiting.iter().min_by_key(|waiter| rank(waiter)).is_some_and(|first| first.0 == ticket)
    }
}

/// The hub's pacing of background sync.
pub(crate) struct Pace {
    state: Mutex<State>,
    turned: tokio::sync::Notify,
}

impl Pace {
    pub(crate) fn new(rate: Option<u64>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                rate: rate.filter(|rate| *rate > 0),
                auto: AUTO_MOST,
                passing: Passing::default(),
                waiting: Vec::new(),
                next: 0,
                free_at: Instant::now(),
                halved: None,
            }),
            turned: tokio::sync::Notify::new(),
        })
    }

    /// Sets the rate, none for no limit; those waiting look again at once.
    pub(crate) fn set_rate(&self, rate: Option<u64>) {
        let mut state = self.state.lock();
        state.rate = rate.filter(|rate| *rate > 0);
        state.free_at = Instant::now();
        drop(state);
        self.turned.notify_waiters();
    }

    /// A place to pass a background transfer for `account`, asked by
    /// `device`: in its turn, waiting at most `wait`; refused as busy after.
    pub(crate) async fn admit(
        self: &Arc<Self>,
        account: &AccountName,
        device: &MachineName,
        wait: Duration,
    ) -> Result<Place, &'static str> {
        if self.turn_of(account, device, wait).await {
            Ok(Place {
                pace: self.clone(),
                account: account.clone(),
                device: device.clone(),
                passed: 0,
                holding: true,
                last: Instant::now(),
            })
        } else {
            Err(BUSY)
        }
    }

    /// Waits for the turn of `account` on `device`, at most `wait`; whether
    /// it came, counted as passing where it did. A wait let go of before it
    /// ends leaves nothing behind (`Waiter`).
    async fn turn_of(&self, account: &AccountName, device: &MachineName, wait: Duration) -> bool {
        let mut waiter = Waiter::new(self, account, device);
        let deadline = Instant::now() + wait;
        loop {
            let turned = self.turned.notified();
            tokio::pin!(turned);
            turned.as_mut().enable();
            if waiter.took() {
                return true;
            }
            if tokio::time::timeout_at(deadline, turned).await.is_err() {
                return false;
            }
        }
    }

    /// When `bytes` more may pass as the rate lets them; now without a rate.
    /// Each passing takes its share of time from when the last one's ended,
    /// time unused piling up to a second's worth at most.
    fn take(&self, bytes: usize) -> Instant {
        let mut state = self.state.lock();
        let now = Instant::now();
        let Some(rate) = state.rate else { return now };
        let floor = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        let start = state.free_at.max(floor);
        state.free_at = start + Duration::from_secs_f64(bytes as f64 / rate as f64);
        start
    }

    /// Looks at how the control connections fare, without a rate: `pressed`,
    /// how many members have calls or answers waiting to be written past a
    /// few each. Halves how many background transfers pass at once while
    /// pressed, every ten seconds at most; grows it back by an eighth while
    /// not.
    pub(crate) fn fare(&self, pressed: usize) {
        let mut state = self.state.lock();
        let now = Instant::now();
        if pressed >= PRESSED_MEMBERS {
            if state.halved.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(10)) {
                state.auto = (state.auto / 2).max(AUTO_LEAST);
                state.halved = Some(now);
            }
        } else if state.auto < AUTO_MOST {
            state.auto = (state.auto + (state.auto / 8).max(1)).min(AUTO_MOST);
            drop(state);
            self.turned.notify_waiters();
        }
    }

    fn leave(&self, account: &AccountName, device: &MachineName) {
        self.state.lock().passing.remove(account, device);
        self.turned.notify_waiters();
    }

    fn waited_for(&self) -> bool {
        !self.state.lock().waiting.is_empty()
    }
}

/// One waiting its turn: its ticket is taken out of the line however the
/// wait ends, so one let go of never stands first in it for good.
struct Waiter<'a> {
    pace: &'a Pace,
    ticket: u64,
    account: AccountName,
    device: MachineName,
    taken: bool,
}

impl<'a> Waiter<'a> {
    fn new(pace: &'a Pace, account: &AccountName, device: &MachineName) -> Self {
        let mut state = pace.state.lock();
        state.next += 1;
        let ticket = state.next;
        state.waiting.push((ticket, account.clone(), device.clone()));
        Self { pace, ticket, account: account.clone(), device: device.clone(), taken: false }
    }

    /// Takes a place if it is this one's turn, counted as passing.
    fn took(&mut self) -> bool {
        let mut state = self.pace.state.lock();
        if !state.turn(self.ticket) {
            return false;
        }
        state.waiting.retain(|waiter| waiter.0 != self.ticket);
        state.passing.add(&self.account, &self.device);
        self.taken = true;
        true
    }
}

impl Drop for Waiter<'_> {
    fn drop(&mut self) {
        if self.taken {
            return;
        }
        self.pace.state.lock().waiting.retain(|waiter| waiter.0 != self.ticket);
        // Another may go in the place this one did not take.
        self.pace.turned.notify_waiters();
    }
}

/// A place a background transfer passes in, held while its bytes move;
/// given back as it is dropped.
pub(crate) struct Place {
    pace: Arc<Pace>,
    account: AccountName,
    device: MachineName,
    /// What passed since the place was last taken.
    passed: u64,
    /// Whether it is counted as passing now.
    holding: bool,
    /// When something last passed.
    last: Instant,
}

impl Place {
    /// When `bytes` of data may pass, as the rate lets them. A transfer
    /// past `QUANTUM` while others wait gives its place to them for a
    /// moment first; one that gave its place back takes it again in its
    /// turn, or past the cap once the moment is over: a transfer under way
    /// is never cut for it.
    pub(crate) async fn pass(&mut self, bytes: usize) -> Instant {
        self.passed += bytes as u64;
        if self.holding && self.passed >= QUANTUM && self.pace.waited_for() {
            self.give_back();
        }
        if !self.holding {
            self.passed = bytes as u64;
            if !self.pace.turn_of(&self.account, &self.device, YIELD_WAIT).await {
                self.pace.state.lock().passing.add(&self.account, &self.device);
            }
            self.holding = true;
        }
        self.last = Instant::now();
        self.pace.take(bytes)
    }

    /// Gives the place back where nothing passed for `IDLE`.
    pub(crate) fn look(&mut self) {
        if self.holding && self.last.elapsed() >= IDLE {
            self.give_back();
        }
    }

    fn give_back(&mut self) {
        self.holding = false;
        self.pace.leave(&self.account, &self.device);
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if self.holding {
            self.pace.leave(&self.account, &self.device);
        }
    }
}

/// How often a transfer's place is looked at for whether it is idle.
pub(crate) fn idle_look() -> Duration {
    IDLE_LOOK
}

/// Looks at how the hub's control connections fare every `LOOK_EVERY`, for
/// as long as the hub runs.
pub(crate) async fn watch(hub: std::sync::Weak<crate::Hub>) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        let Some(hub) = hub.upgrade() else { return };
        let pressed = hub.urgent_waiting().iter().filter(|waiting| **waiting >= URGENT_WAITING).count();
        hub.pace.fare(pressed);
    }
}

/// How long a background transfer waits its turn.
pub(crate) fn admit_wait() -> Duration {
    ADMIT_WAIT
}
