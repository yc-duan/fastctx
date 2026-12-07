//! How the hub paces the background sync it relays between machines
//! (`design-3`, 4.3): the transfers an asset sync asks of a machine and the
//! hub passes on, never what someone waits for — a page, a picture, a file —
//! nor the control connections. Control comes first, then what someone waits
//! for, then background sync, whether or not a rate is set.
//!
//! With a rate the super administrator set (`HubFile::background_rate`, none
//! by default), the background bytes of the whole hub pass on one clock at
//! that rate, a second's worth gathering at most: what passed stays on the
//! clock whichever transfer passed it, so transfers that come and go, or a
//! rate set lower, never pass more. As many transfers pass at once as keep
//! the longest wait for one message of 1 MiB within `LONGEST_WAIT` at that
//! rate; their places go by account and then by device, the rest waiting
//! their turn for `ADMIT_WAIT` and refused as busy after it, which the
//! asking machine takes as "later" and asks again in its next pass. Places
//! are judged as an exchange is asked, never within its answer, so an object
//! under way comes whole: while another waits, a transfer that held its
//! place `HOLD_MOST` is ended as busy as it asks again, and so are those
//! beyond the places a rate set lower gives. A transfer that passed nothing
//! for `IDLE` (a machine keeps a line open a while for its next exchange)
//! gives its place back, and as it asks again takes one only where one is
//! free. A message booked at a rate since set anew is booked again at it.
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

/// The longest message a background transfer passes: a run of an object's
/// bytes and what frames it.
const FRAME: u64 = 1024 * 1024 + 64 * 1024;
/// How long the longest wait for a message may be, as places are counted:
/// all of them each passing one `FRAME` before it.
const PLACES_WAIT: u64 = 12;
/// How long a background transfer waits its turn before it is refused as
/// busy: within what the asking machine waits for its first answer, with
/// the machine it asks of waiting on its own turn too.
const ADMIT_WAIT: Duration = Duration::from_secs(10);
/// The longest a message waits for the rate: well within the 30 s a line's
/// end waits for the other before it ends the line. One that would wait
/// longer ends its transfer as busy.
const LONGEST_WAIT: Duration = Duration::from_secs(15);
/// How much of the rate gathers while little passes.
const GATHERS: Duration = Duration::from_secs(1);
/// How long a transfer holds its place while another waits for one.
const HOLD_MOST: Duration = Duration::from_secs(60);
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
    /// When the next background byte may pass, at the rate: one clock for
    /// the whole hub.
    clock: Instant,
    /// How many times the rate was set: a message booked before is booked
    /// again at the rate set since.
    epoch: u64,
    /// When the number without a rate was last halved.
    halved: Option<Instant>,
}

impl State {
    /// How many pass at once: with a rate, as many as keep the longest wait
    /// for a message within `PLACES_WAIT` seconds.
    fn cap(&self) -> usize {
        match self.rate {
            Some(rate) => usize::try_from((rate.saturating_mul(PLACES_WAIT) / FRAME).max(1)).unwrap_or(usize::MAX),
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
                clock: Instant::now(),
                epoch: 0,
                halved: None,
            }),
            turned: tokio::sync::Notify::new(),
        })
    }

    /// Sets the rate, none for no limit; those waiting look again at once.
    /// What passed stays on the clock; transfers beyond the places the new
    /// rate gives end at their next message.
    pub(crate) fn set_rate(&self, rate: Option<u64>) {
        {
            let mut state = self.state.lock();
            state.rate = rate.filter(|rate| *rate > 0);
            state.epoch += 1;
        }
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
                holding: true,
                last: Instant::now(),
                since: Instant::now(),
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
                // The one ranked next may have a place free too.
                self.turned.notify_waiters();
                return true;
            }
            if tokio::time::timeout_at(deadline, turned).await.is_err() {
                return false;
            }
        }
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
    /// Whether it is counted as passing now.
    holding: bool,
    /// When something last passed.
    last: Instant,
    /// When it took its place.
    since: Instant,
}

impl Place {
    /// When `bytes` of data may pass, on the hub's clock, and the rate's
    /// epoch it was booked at; why the transfer ends instead. As it `asks`
    /// (the message begins an exchange): it gave its place back while idle
    /// and none is free, it had its turn while another waits, or more pass
    /// than the rate gives places for. Any message: the clock is further
    /// ahead than a message may wait.
    pub(crate) fn pass(&mut self, bytes: usize, asks: bool) -> Result<(Instant, u64), &'static str> {
        let now = Instant::now();
        let mut state = self.pace.state.lock();
        if asks && !self.holding {
            if !state.waiting.is_empty() || state.passing.total >= state.cap() {
                return Err(BUSY);
            }
            state.passing.add(&self.account, &self.device);
            self.holding = true;
            self.since = now;
        } else if asks
            && (state.passing.total > state.cap()
                || (!state.waiting.is_empty() && now.duration_since(self.since) >= HOLD_MOST))
        {
            state.passing.remove(&self.account, &self.device);
            self.holding = false;
            drop(state);
            self.pace.turned.notify_waiters();
            return Err(BUSY);
        }
        self.last = now;
        let epoch = state.epoch;
        let Some(rate) = state.rate else { return Ok((now, epoch)) };
        let start = state.clock.max(now.checked_sub(GATHERS).unwrap_or(now));
        if start > now + LONGEST_WAIT {
            return Err(BUSY);
        }
        state.clock = start + Duration::from_secs_f64(bytes as f64 / rate as f64);
        Ok((start.max(now), epoch))
    }

    /// Whether the rate is still the one of `epoch`.
    pub(crate) fn current(&self, epoch: u64) -> bool {
        self.pace.state.lock().epoch == epoch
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
