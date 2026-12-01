//! How soon a device is given a stream's succession whole: no sooner than
//! the bytes of those it was given whole before take at a set rate. A device
//! that asks with no mark of what it holds, one of a release before or one
//! that holds nothing yet, is answered whole every time; many of them asking
//! after every few records fill the hub's line with the same facts. Each
//! device waits its own turn here, in the order it asked and holding none of
//! the hub's asset work meanwhile, so what it is given whole comes at a rate
//! the line bears.
//!
//! A release before asks after a stream twice in a row where it takes the
//! stream's frames: once to see where it stands, once more as it takes them.
//! Were the second to wait out the first's bytes, a long succession would
//! never let it reach the frames. So a device that waited its turn for a
//! stream's succession may ask after the same stream once more within a
//! while without waiting; what that answer takes is counted all the same.
//!
//! What a whole answer takes is counted once it is on its way, in the bytes
//! it went in: one never sent, too large to send, or answered otherwise once
//! made holds no device back.

use fastctx_platform::readings::counter_of;
use fastctx_platform::sync::Mutex;
use fastctx_types::assets::{Reply, Request};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The bytes of whole successions a device is given a second, over time.
const RATE: u64 = 32 << 10;
/// The longest an asking waits its device's turn.
const WAITS: Duration = Duration::from_secs(25);
/// How long a device that waited its turn for a stream may ask after the
/// same stream once more without waiting.
const AGAIN: Duration = Duration::from_secs(30);
/// Devices kept at least before those that hold nothing back are let go.
const KEPT: usize = 4096;
/// How long after it came the hub waits for anything on an asking's way: its
/// asker gives up a minute after asking, and the answer is still to be made
/// and sent.
pub(crate) const WITHIN: Duration = Duration::from_secs(45);

/// What an asker is told whose turn is not within the wait: it asks again.
pub(crate) const PACED: &str =
    "this device was given a stream's whole succession lately and is given the next in a while: it is asked for again";
/// What answering a succession to be given whole says inside the hub before
/// its device's turn came (`serve::Whole::Waits`); never sent.
pub(crate) const WHOLE: &str = "a stream's succession given whole waits its device's turn";

#[derive(Default)]
pub(crate) struct Pace {
    devices: Mutex<Devices>,
}

#[derive(Default)]
struct Devices {
    all: HashMap<[u8; 32], Arc<Device>>,
    /// How many are kept when those that hold nothing back are next let go.
    sweep_at: usize,
}

#[derive(Default)]
struct Device {
    /// One asking of the device at a time, in the order they came.
    order: Arc<tokio::sync::Mutex<()>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// When the next whole succession may begin.
    next: Option<Instant>,
    /// The streams the device may ask after once more without waiting, each
    /// until when.
    again: HashMap<(String, String), Instant>,
}

impl State {
    /// Whether anything the device was given still holds it back.
    fn holds(&self, now: Instant) -> bool {
        self.next.is_some_and(|next| next > now) || self.again.values().any(|until| *until > now)
    }
}

/// A device's turn to be given a stream's succession whole: let go once what
/// it was given is counted, or unused.
pub(crate) struct Turn {
    device: Arc<Device>,
    stream: (String, String),
    /// The device's order, held until the answer is counted; none for an
    /// asking again.
    order: Option<tokio::sync::OwnedMutexGuard<()>>,
}

/// The scope and stream `request` asks the succession of, counted as asked.
pub(crate) fn succession(request: &Request) -> Option<(String, String)> {
    let Request::Succession { scope, stream, .. } = request else { return None };
    counter_of("assets.succession", "asked").add(1);
    Some((scope.clone(), stream.clone()))
}

/// How many facts `reply` gives, where it gives a stream's succession whole.
pub(crate) fn whole(reply: &Result<Reply, String>) -> Option<usize> {
    match reply {
        Ok(Reply::Succession { epochs, gaps, unchanged: None, .. }) => Some(epochs.len() + gaps.len()),
        _ => None,
    }
}

impl Pace {
    fn device(&self, key: &[u8; 32]) -> Arc<Device> {
        let mut devices = self.devices.lock();
        if devices.all.len() >= devices.sweep_at.max(KEPT) {
            let now = Instant::now();
            // A device whose turn is held is kept: its next asking keeps the
            // order that turn is in.
            devices.all.retain(|_, device| Arc::strong_count(device) > 1 || device.state.lock().holds(now));
            devices.sweep_at = devices.all.len() * 2;
        }
        devices.all.entry(*key).or_default().clone()
    }

    /// The device's turn to be given `scope`'s `stream` whole, asked by
    /// `by`: right away where it waited its turn for that stream lately and
    /// asks after it again; else after the askings of it that came before,
    /// and no sooner than what it was given allows. Refused where that is
    /// further off than an asker waits, or than `by`.
    pub(crate) async fn turn(&self, key: &[u8; 32], scope: &str, stream: &str, by: Instant) -> Result<Turn, String> {
        let device = self.device(key);
        let stream = (scope.to_string(), stream.to_string());
        let asked = Instant::now();
        {
            let mut state = device.state.lock();
            state.again.retain(|_, until| *until > asked);
            if state.again.remove(&stream).is_some() {
                drop(state);
                counter_of("assets.succession", "again").add(1);
                return Ok(Turn { device, stream, order: None });
            }
        }
        let latest = by.min(asked + WAITS);
        let paced = || {
            counter_of("assets.succession", "paced").add(1);
            PACED.to_string()
        };
        let Ok(order) = tokio::time::timeout_at(latest.into(), device.order.clone().lock_owned()).await else {
            return Err(paced());
        };
        let next = device.state.lock().next;
        if let Some(next) = next
            && next > Instant::now()
        {
            if next > latest {
                return Err(paced());
            }
            tokio::time::sleep_until(next.into()).await;
        }
        Ok(Turn { device, stream, order: Some(order) })
    }
}

impl Turn {
    /// The device was given the stream's succession whole, `facts` facts in
    /// `bytes`: what it is given whole next waits these out at the rate, and
    /// where it waited its turn for this one, it may ask after the stream
    /// once more without waiting.
    pub(crate) fn gave(self, facts: usize, bytes: usize) {
        let now = Instant::now();
        {
            let mut state = self.device.state.lock();
            let from = state.next.map_or(now, |next| next.max(now));
            state.next = Some(from + Duration::from_micros(bytes as u64 * 1_000_000 / RATE));
            if self.order.is_some() {
                state.again.insert(self.stream.clone(), now + AGAIN);
            }
        }
        let count = |kind: &str, by: u64| counter_of("assets.succession", kind).add(by);
        count("whole", 1);
        count("whole_bytes", bytes as u64);
        let sizes = [(1 << 10, "bytes_1k"), (16 << 10, "bytes_16k"), (256 << 10, "bytes_256k"), (4 << 20, "bytes_4m")];
        count(bucket(bytes, &sizes, "bytes_more"), 1);
        let counts = [(0, "facts_0"), (2, "facts_2"), (16, "facts_16"), (128, "facts_128"), (1024, "facts_1024")];
        count(bucket(facts, &counts, "facts_more"), 1);
    }
}

/// The name of the first bound `value` is within, else `beyond`.
fn bucket(value: usize, bounds: &[(usize, &'static str)], beyond: &'static str) -> &'static str {
    bounds.iter().find(|(bound, _)| value <= *bound).map_or(beyond, |(_, name)| name)
}
