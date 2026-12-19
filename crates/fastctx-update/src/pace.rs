//! A slow source stays in the race while a second source starts. Sample
//! recent progress as well as the whole request: a fast burst before a
//! long trickle must not hide the time still needed to finish.

use std::time::{Duration, Instant};

/// Connections that fail running before a source is given up.
pub const TRIES: u32 = 5;
/// How long a source goes from its request before its speed is judged.
pub const SAMPLE: Duration = Duration::from_secs(12);
/// If the server omitted a length, a trickle is still observable.
const UNKNOWN_RATE: f64 = 256.0 * 1024.0;
/// Within how long a source must look like finishing not to be slow.
pub const SOON: Duration = Duration::from_secs(3 * 60);
/// How long a source may bring nothing once bytes came, before it stopped.
pub const QUIET: Duration = Duration::from_secs(30);
/// How many sources bring one package at once.
pub const AT_ONCE: usize = 3;

/// What a source looks like now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It goes, or has not had its time yet.
    Promising,
    /// At its speed it would take too long: another is tried beside it.
    Slow,
    /// It brought nothing more for `QUIET`.
    Stopped,
}

/// The bytes one source brought, as they came.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    started: Instant,
    first: Option<(Instant, u64)>,
    last: (Instant, u64),
    previous: (Instant, u64),
    window: (Instant, u64),
}

impl Pace {
    pub fn new(now: Instant) -> Self {
        Self { started: now, first: None, last: (now, 0), previous: (now, 0), window: (now, 0) }
    }

    /// The source has brought `brought` bytes by `now`.
    pub fn heard(&mut self, now: Instant, brought: u64) {
        if brought < self.last.1 {
            // A source that ignored Range replaced its partial file.
            self.first = None;
            self.previous = (now, brought);
            self.window = self.previous;
            self.last = self.previous;
        }
        if brought > 0 {
            self.first.get_or_insert((now, brought));
        }
        if brought > self.last.1 {
            self.last = (now, brought);
        }
        if now.saturating_duration_since(self.window.0) >= SAMPLE / 2 {
            self.previous = self.window;
            self.window = (now, brought);
        }
    }

    /// Keep two adjacent half windows so an isolated progress event
    /// cannot reset the decision. The clock also advances between chunks.
    pub fn verdict(&self, now: Instant, total: Option<u64>) -> Verdict {
        let (last_at, brought) = self.last;
        if total.is_some_and(|total| brought >= total) {
            return Verdict::Promising;
        }
        if self.first.is_some() && now.saturating_duration_since(last_at) >= QUIET {
            return Verdict::Stopped;
        }
        if now.saturating_duration_since(self.started) < SAMPLE {
            return Verdict::Promising;
        }
        let (start, before) = self.previous;
        let seconds = now.saturating_duration_since(start).as_secs_f64();
        let bytes = brought.saturating_sub(before);
        if bytes == 0 || self.first.is_none() {
            return Verdict::Slow;
        }
        let rate = bytes as f64 / seconds;
        let slow = match total {
            Some(size) => size.saturating_sub(brought) as f64 > rate * SOON.as_secs_f64(),
            None => rate < UNKNOWN_RATE,
        };
        if slow { Verdict::Slow } else { Verdict::Promising }
    }

    /// Its speed in bytes a second since its first byte; none until more
    /// came after that.
    pub fn speed(&self) -> Option<u64> {
        let (first_at, first) = self.first?;
        let (last_at, brought) = self.last;
        let going = last_at.duration_since(first_at).as_secs_f64();
        (brought > first && going > 0.0).then(|| ((brought - first) as f64 / going) as u64)
    }
}
