//! How soon a device is given a stream's succession whole: no sooner than
//! the bytes of those it was given whole before take at a set rate. A device
//! that asks with no mark of what it holds, one of a release before or one
//! that holds nothing yet, is answered whole every time; many of them asking
//! after every few records fill the hub's line with the same facts. Each
//! device waits its own turn here, in the order it asked and holding none of
//! the hub's asset work meanwhile, so what it is given whole comes at a rate
//! the line bears.
//!
//! No stream of a device waits for good. A release before asks after a
//! stream twice in a row where it takes the stream's frames: once to see
//! where it stands, once more as it takes them, after the first answer came
//! over a line that may be slow and was installed. So a device given a
//! stream whole after waiting its turn may ask after the same stream once
//! more without waiting until a minute past the time what it was given takes
//! at the rate. And a stream refused its turn is let through once it has
//! been refused for longer than `PATIENCE`, however its device's other
//! streams keep the turn. What either answer takes is counted all the same.
//!
//! What a whole answer takes is counted once it is on its way as it was
//! made, in the bytes it went in, from when its sending began: one never
//! sent, too large to send, or answered otherwise once made holds no device
//! back.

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
/// How long past the time what a device was given takes at the rate it may
/// still ask after the same stream once more without waiting.
const AGAIN: Duration = Duration::from_secs(60);
/// How long a stream of a device may be refused its turn before it is let
/// through.
const PATIENCE: Duration = Duration::from_secs(90);
/// How long a refused stream is remembered with no asking of it.
const REMEMBERED: Duration = Duration::from_secs(600);
/// The most streams of one device remembered each way.
const STREAMS: usize = 4096;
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

type Stream = (String, String);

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
    again: HashMap<Stream, Instant>,
    /// The streams refused their turn, each since when it was first refused,
    /// and when it was last asked after.
    refused: HashMap<Stream, (Instant, Instant)>,
}

impl State {
    /// Lets go of what no longer holds anything back.
    fn prune(&mut self, now: Instant) {
        self.again.retain(|_, until| *until > now);
        self.refused.retain(|_, (_, last)| now.duration_since(*last) < REMEMBERED);
    }

    /// Whether anything the device was given still holds it back.
    fn holds(&self, now: Instant) -> bool {
        self.next.is_some_and(|next| next > now) || !self.again.is_empty() || !self.refused.is_empty()
    }
}

/// Keeps `map` within `STREAMS`, letting go of the one `age` puts first.
fn bounded<V>(map: &mut HashMap<Stream, V>, age: impl Fn(&V) -> Instant) {
    while map.len() > STREAMS {
        let Some(oldest) = map.iter().min_by_key(|(_, value)| age(value)).map(|(key, _)| key.clone()) else { return };
        map.remove(&oldest);
    }
}

/// A device's turn to be given a stream's succession whole: let go once what
/// it was given is counted, or unused.
pub(crate) struct Turn {
    device: Arc<Device>,
    stream: Stream,
    /// The device's order, held until the answer is counted; none for an
    /// asking let through without waiting.
    order: Option<tokio::sync::OwnedMutexGuard<()>>,
    /// Whether the asking gave a mark of what its device holds: one given
    /// whole then holds facts that changed.
    marked: bool,
}

/// A stream's succession asked after.
pub(crate) struct Asked {
    scope: String,
    stream: String,
    marked: bool,
}

/// The stream `request` asks the succession of, and whether it gave a mark,
/// counted as asked.
pub(crate) fn succession(request: &Request) -> Option<Asked> {
    let Request::Succession { scope, stream, same, marks } = request else { return None };
    counter_of("assets.succession", "asked").add(1);
    Some(Asked { scope: scope.clone(), stream: stream.clone(), marked: same.is_some() && *marks == Some(true) })
}

/// How many facts `reply` gives, where it gives a stream's succession whole.
pub(crate) fn whole(reply: &Result<Reply, String>) -> Option<usize> {
    match reply {
        Ok(Reply::Succession { epochs, gaps, unchanged: None, .. }) => Some(epochs.len() + gaps.len()),
        _ => None,
    }
}

/// Whether `reply` says a stream's succession stands unchanged.
pub(crate) fn unchanged(reply: &Result<Reply, String>) -> bool {
    matches!(reply, Ok(Reply::Succession { unchanged: Some(_), .. }))
}

/// An answer that a stream's succession stands unchanged went on its way.
pub(crate) fn told_unchanged() {
    counter_of("assets.succession", "unchanged").add(1);
}

impl Pace {
    fn device(&self, key: &[u8; 32]) -> Arc<Device> {
        let mut devices = self.devices.lock();
        if devices.all.len() >= devices.sweep_at.max(KEPT) {
            let now = Instant::now();
            // A device whose turn is held is kept: its next asking keeps the
            // order that turn is in.
            devices.all.retain(|_, device| {
                Arc::strong_count(device) > 1 || {
                    let mut state = device.state.lock();
                    state.prune(now);
                    state.holds(now)
                }
            });
            devices.sweep_at = devices.all.len() * 2;
        }
        devices.all.entry(*key).or_default().clone()
    }

    /// The device's turn to be given `scope`'s `stream` whole, asked by
    /// `by`: right away where it may ask after that stream again, or the
    /// stream was refused its turn long enough; else after the askings of it
    /// that came before, and no sooner than what it was given allows.
    /// Refused where that is further off than an asker waits, or than `by`.
    pub(crate) async fn turn(&self, key: &[u8; 32], asked_after: &Asked, by: Instant) -> Result<Turn, String> {
        let device = self.device(key);
        let stream = (asked_after.scope.clone(), asked_after.stream.clone());
        let marked = asked_after.marked;
        let asked = Instant::now();
        {
            let mut state = device.state.lock();
            state.prune(asked);
            let waited = state.refused.get(&stream).is_some_and(|(since, _)| asked.duration_since(*since) >= PATIENCE);
            let again = state.again.remove(&stream).is_some();
            if again || waited {
                state.refused.remove(&stream);
                drop(state);
                counter_of("assets.succession", if again { "again" } else { "waited" }).add(1);
                return Ok(Turn { device, stream, order: None, marked });
            }
        }
        let latest = by.min(asked + WAITS);
        let refuse = |device: &Device, stream: &Stream| {
            counter_of("assets.succession", "paced").add(1);
            let mut state = device.state.lock();
            let now = Instant::now();
            state.refused.entry(stream.clone()).and_modify(|(_, last)| *last = now).or_insert((asked, now));
            bounded(&mut state.refused, |(_, last)| *last);
            PACED.to_string()
        };
        let Ok(order) = tokio::time::timeout_at(latest.into(), device.order.clone().lock_owned()).await else {
            return Err(refuse(&device, &stream));
        };
        // What another answer of the device was given while this one slept
        // moves its time on: read again on waking.
        loop {
            let next = device.state.lock().next;
            match next {
                Some(next) if next > Instant::now() => {
                    if next > latest {
                        return Err(refuse(&device, &stream));
                    }
                    tokio::time::sleep_until(next.into()).await;
                }
                _ => break,
            }
        }
        Ok(Turn { device, stream, order: Some(order), marked })
    }
}

impl Turn {
    /// The device was given the stream's succession whole, `facts` facts in
    /// `bytes`, its sending begun at `began`: what it is given whole next
    /// waits these out at the rate, and where it waited its turn for this
    /// one, it may ask after the stream once more without waiting.
    pub(crate) fn gave(self, facts: usize, bytes: usize, began: Instant) {
        let now = Instant::now();
        {
            let mut state = self.device.state.lock();
            let from = state.next.map_or(began, |next| next.max(began));
            let next = from + Duration::from_micros(bytes as u64 * 1_000_000 / RATE);
            state.next = Some(next);
            state.refused.remove(&self.stream);
            if self.order.is_some() {
                state.again.insert(self.stream.clone(), next.max(now) + AGAIN);
                bounded(&mut state.again, |until| *until);
            }
        }
        let count = |kind: &str, by: u64| counter_of("assets.succession", kind).add(by);
        count("whole", 1);
        if self.marked {
            count("changed", 1);
        }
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
