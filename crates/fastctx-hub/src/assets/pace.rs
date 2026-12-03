//! How soon a device is given a stream's succession whole again: no sooner
//! than the bytes of those it was given whole again before take at a set
//! rate. A device of a release before asks with no mark of what it holds and
//! is answered whole every time; many of them asking after the same streams
//! every few records fill the hub's line with the same facts. A stream given
//! whole to a device again within `REPEAT` waits that device's own turn here,
//! in the order it asked and holding none of the hub's asset work meanwhile,
//! so what such devices are given again comes at a rate the line bears.
//!
//! What this release asks is never held back: it asks with marks and is
//! given whole only what changed or is new to it. Nor is a stream a device
//! was not given whole lately: one starting, or back after a while, takes
//! what it needs as soon as the hub can give it, as before any pacing; a
//! device of a release before only `AT_ONCE` of them at a time, so its first
//! askings hold no more of the hub's work than a desktop's pass asks at once.
//!
//! No stream of a device waits for good. A release before asks after a
//! stream twice in a row where it takes the stream's frames: once to see
//! where it stands, once more as it takes them, after the first answer came
//! over a line that may be slow and was installed. So a device given a
//! stream whole, however it came to be, may ask after the same stream once
//! more without waiting until a minute past the time what it was given takes
//! at the rate: the second asking of the two is never held behind what its
//! device's other streams took meanwhile. And a stream refused its turn is
//! let through once it has been refused for longer than `PATIENCE`, however
//! its device's other streams keep the turn. What either answer takes is
//! counted, as any given again is.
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

/// The bytes of whole successions a device is given again a second, over
/// time.
const RATE: u64 = 32 << 10;
/// How long a stream given whole to a device counts as given lately: asked
/// after again within it, it is given again, and paced.
const REPEAT: Duration = Duration::from_secs(600);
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
/// The most whole successions a device of a release before is made or sent
/// at once without waiting its turn.
const AT_ONCE: usize = 4;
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

struct Device {
    /// One asking of the device at a time, in the order they came.
    order: Arc<tokio::sync::Mutex<()>>,
    /// The askings of it let through without waiting its turn, being made or
    /// sent (`AT_ONCE`).
    fresh: Arc<tokio::sync::Semaphore>,
    state: Mutex<State>,
}

impl Default for Device {
    fn default() -> Self {
        Self { order: Arc::default(), fresh: Arc::new(tokio::sync::Semaphore::new(AT_ONCE)), state: Mutex::default() }
    }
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
    /// The streams given whole lately, each when it was last given.
    given: HashMap<Stream, Instant>,
}

impl State {
    /// Lets go of what no longer holds anything back.
    fn prune(&mut self, now: Instant) {
        self.again.retain(|_, until| *until > now);
        self.refused.retain(|_, (_, last)| now.duration_since(*last) < REMEMBERED);
        self.given.retain(|_, at| now.duration_since(*at) < REPEAT);
    }

    /// Whether anything the device was given still holds it back.
    fn holds(&self, now: Instant) -> bool {
        self.next.is_some_and(|next| next > now)
            || !self.again.is_empty()
            || !self.refused.is_empty()
            || !self.given.is_empty()
    }
}

/// Keeps `map` within `STREAMS`, letting go of the one `age` puts first.
fn bounded<V>(map: &mut HashMap<Stream, V>, age: impl Fn(&V) -> Instant) {
    while map.len() > STREAMS {
        let Some(oldest) = map.iter().min_by_key(|(_, value)| age(value)).map(|(key, _)| key.clone()) else { return };
        map.remove(&oldest);
    }
}

/// How an asking came to its turn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Came {
    /// Asked with marks, or of a stream not given its device whole lately.
    Fresh,
    /// Asked once more right after a stream was given whole.
    Again,
    /// Refused its turn long enough.
    Waited,
    /// After the askings of its device that came before.
    Queued,
}

/// A device's turn to be given a stream's succession whole: let go once what
/// it was given is counted, or unused.
pub(crate) struct Turn {
    device: Arc<Device>,
    stream: Stream,
    /// The device's order, held until the answer is counted; none for an
    /// asking let through without waiting.
    _order: Option<tokio::sync::OwnedMutexGuard<()>>,
    /// One of the device's places for an asking let through fresh, held as
    /// long.
    _fresh: Option<tokio::sync::OwnedSemaphorePermit>,
    /// Whether the asking gave a mark of what its device holds: one given
    /// whole then holds facts that changed.
    marked: bool,
    /// Whether the asker asks with marks, as this release does.
    marks: bool,
    came: Came,
}

/// A stream's succession asked after.
pub(crate) struct Asked {
    scope: String,
    stream: String,
    marked: bool,
    /// Whether the asker asks with marks, as this release does.
    marks: bool,
}

/// The stream `request` asks the succession of, and whether it gave a mark,
/// counted as asked.
pub(crate) fn succession(request: &Request) -> Option<Asked> {
    let Request::Succession { scope, stream, same, marks } = request else { return None };
    counter_of("hub.succession", "asked").add(1);
    let asks = *marks == Some(true);
    Some(Asked { scope: scope.clone(), stream: stream.clone(), marked: same.is_some() && asks, marks: asks })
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
    counter_of("hub.succession", "unchanged").add(1);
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
    /// `by`: right away where the asker asks with marks, the stream was not
    /// given it whole lately, it may ask after that stream again, or the
    /// stream was refused its turn long enough; else after the askings of it
    /// that came before, and no sooner than what it was given again allows.
    /// Refused where that is further off than an asker waits, or than `by`.
    pub(crate) async fn turn(&self, key: &[u8; 32], asked_after: &Asked, by: Instant) -> Result<Turn, String> {
        let device = self.device(key);
        let stream = (asked_after.scope.clone(), asked_after.stream.clone());
        let marked = asked_after.marked;
        let asked = Instant::now();
        let latest = by.min(asked + WAITS);
        let refuse = |device: &Device, stream: &Stream| {
            counter_of("hub.succession", "paced").add(1);
            let mut state = device.state.lock();
            let now = Instant::now();
            state.refused.entry(stream.clone()).and_modify(|(_, last)| *last = now).or_insert((asked, now));
            bounded(&mut state.refused, |(_, last)| *last);
            PACED.to_string()
        };
        let through = {
            let mut state = device.state.lock();
            state.prune(asked);
            let fresh = asked_after.marks || !state.given.contains_key(&stream);
            let waited = state.refused.get(&stream).is_some_and(|(since, _)| asked.duration_since(*since) >= PATIENCE);
            let again = !fresh && state.again.remove(&stream).is_some();
            (fresh || again || waited).then(|| {
                if !fresh || asked_after.marks || waited {
                    state.refused.remove(&stream);
                }
                let came = if fresh && asked_after.marks {
                    (Came::Fresh, "fresh_marks")
                } else if fresh && waited {
                    (Came::Fresh, "fresh_waited")
                } else if fresh {
                    (Came::Fresh, "fresh_new")
                } else if again {
                    (Came::Again, "again")
                } else {
                    (Came::Waited, "waited")
                };
                (came, waited)
            })
        };
        if let Some(((came, kind), waited)) = through {
            // A device of a release before takes one of its places for what
            // it is given fresh, waiting no longer than an asker waits, and
            // refused so counts towards being let through. This release's
            // nodes bound their own askings and are not held.
            let permit = if came == Came::Fresh && !asked_after.marks && !waited {
                let place = device.fresh.clone().acquire_owned();
                match tokio::time::timeout_at(latest.into(), place).await {
                    Ok(Ok(permit)) => Some(permit),
                    _ => return Err(refuse(&device, &stream)),
                }
            } else {
                None
            };
            if permit.is_some() {
                device.state.lock().refused.remove(&stream);
            }
            counter_of("hub.succession", kind).add(1);
            let marks = asked_after.marks;
            return Ok(Turn { device, stream, _order: None, _fresh: permit, marked, marks, came });
        }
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
        Ok(Turn {
            device,
            stream,
            _order: Some(order),
            _fresh: None,
            marked,
            marks: asked_after.marks,
            came: Came::Queued,
        })
    }
}

impl Turn {
    /// The device was given the stream's succession whole, `facts` facts in
    /// `bytes`, its sending begun at `began`: the stream counts as given it
    /// lately; given again, what it is given whole again next waits these
    /// out at the rate; and but for the asking once more itself, a device of
    /// a release before may ask after the stream once more without waiting.
    pub(crate) fn gave(self, facts: usize, bytes: usize, began: Instant) {
        let now = Instant::now();
        {
            let mut state = self.device.state.lock();
            state.given.entry(self.stream.clone()).and_modify(|at| *at = (*at).max(now)).or_insert(now);
            bounded(&mut state.given, |at| *at);
            state.refused.remove(&self.stream);
            let takes = Duration::from_micros(bytes as u64 * 1_000_000 / RATE);
            if self.came != Came::Fresh {
                let from = state.next.map_or(began, |next| next.max(began));
                state.next = Some(from + takes);
            }
            if !self.marks && self.came != Came::Again {
                let until = state.next.unwrap_or(now).max(began + takes).max(now) + AGAIN;
                state.again.insert(self.stream.clone(), until);
                bounded(&mut state.again, |until| *until);
            }
        }
        let count = |kind: &str, by: u64| counter_of("hub.succession", kind).add(by);
        count("whole", 1);
        if self.marked {
            count("changed", 1);
        }
        count("whole_bytes", bytes as u64);
        // Given without counting against its device: how much of what is
        // given whole no pacing holds back.
        if self.came == Came::Fresh {
            count("whole_free_bytes", bytes as u64);
        }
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
