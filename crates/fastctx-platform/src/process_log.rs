//! Where this process writes what its own machinery has to tell, such as a
//! task that stopped on a fault: the log the process names as it starts, or
//! standard error until it names one. A process kept by a service often has
//! no terminal, and its standard error may go nowhere anyone reads.

use std::sync::OnceLock;
use std::time::Duration;

/// What writes a line to the process's log, and what waits for the lines
/// written so far to be on disk, at most the time given.
pub struct Sink {
    pub line: Box<dyn Fn(&str) + Send + Sync>,
    pub flush: Box<dyn Fn(Duration) + Send + Sync>,
}

static SINK: OnceLock<Sink> = OnceLock::new();

/// Names the process's log, once.
pub fn to(sink: Sink) {
    let _ = SINK.set(sink);
}

/// Writes `text`, a line, to the process's log.
pub fn line(text: &str) {
    match SINK.get() {
        Some(sink) => (sink.line)(text),
        None => eprintln!("{text}"),
    }
}

/// Waits, at most `within`, for what was written to be on disk: before the
/// process ends at once.
pub fn flush(within: Duration) {
    if let Some(sink) = SINK.get() {
        (sink.flush)(within);
    }
}
