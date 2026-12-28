//! MCP's stdio transport: one JSON-RPC message per line in each direction.
//!
//! Standard input is read on a thread of its own, outside the async
//! runtime: a writer the host leaked to another process can keep a read
//! waiting forever, and that must not hold up anything else. A read error
//! is kept apart from the end of input, so neither is mistaken for the
//! other. Standard output has one writer, so lines never interleave.
//!
//! The host's process ending is a second sign the session is over: a host
//! that dies without its writer closing, because another process inherited
//! it, would otherwise leave this server running for good.

use std::io::{self, BufRead as _, Read as _, Write as _};

use fastctx_types::contract::REQUEST_BYTES;

use tokio::sync::{mpsc, oneshot};

/// What reading standard input yields: a line, or why reading stopped.
pub enum Input {
    Line(Vec<u8>),
    TooLong,
    Failed(io::Error),
    Ended,
}

/// Lines from standard input until it ends.
pub fn input() -> mpsc::Receiver<Input> {
    let (sender, receiver) = mpsc::channel(1);
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut stdin = stdin.lock();
        loop {
            // One transport record can be no larger than the local call
            // it carries, plus the newline. Drain just that record on error.
            let mut line = Vec::new();
            let result = (&mut stdin).take(REQUEST_BYTES as u64 + 1).read_until(b'\n', &mut line);
            let item = match result {
                Ok(0) => Input::Ended,
                Ok(n) if n > REQUEST_BYTES && !line.ends_with(b"\n") => match stdin.skip_until(b'\n') {
                    Ok(_) => Input::TooLong,
                    Err(error) => Input::Failed(error),
                },
                Ok(_) => {
                    if line.ends_with(b"\n") {
                        line.pop();
                    }
                    Input::Line(line)
                }
                Err(error) => Input::Failed(error),
            };
            let last = matches!(item, Input::Ended | Input::Failed(_));
            if sender.blocking_send(item).is_err() || last {
                return;
            }
        }
    });
    receiver
}

/// The one writer of standard output.
#[derive(Clone)]
pub struct Output {
    sender: mpsc::Sender<Line>,
}

struct Line {
    text: String,
    receipt: Option<oneshot::Sender<Result<(), String>>>,
    answer: Option<crate::answer::Answer>,
    media: Option<tokio::sync::OwnedSemaphorePermit>,
}

/// A single oversized line closes the host's transport for every later
/// tool call. Check the actual escaped JSON, not the text/token estimate.
/// An undelivered answer must not acknowledge its attached messages.
fn encode(message: &serde_json::Value, limit: usize) -> (String, bool) {
    let text = message.to_string();
    if text.len() < limit {
        return (text, true);
    }
    let id = &message["id"];
    let failure = crate::error_response(
        id,
        -32603,
        "Reply too large for the host. The action may have completed. Check its output before retrying; request fewer files at a time.",
    ).to_string();
    if failure.len() < limit {
        (failure, false)
    } else {
        (crate::error_response(&serde_json::Value::Null, -32600, "Request id too large").to_string(), false)
    }
}

impl Output {
    /// Starts the writer; the returned task ends once every `Output` is
    /// dropped and every line is written.
    pub fn start() -> (Self, tokio::task::JoinHandle<io::Result<()>>) {
        let (sender, mut receiver) = mpsc::channel::<Line>(8);
        // A slow local receipt must not stop pings and unrelated replies.
        // Receipts still settle in the exact order of successful flushes.
        let (receipts, mut sent) = mpsc::channel::<crate::answer::Answer>(16);
        let acknowledge = tokio::spawn(async move {
            while let Some(answer) = sent.recv().await {
                answer.sent().await;
            }
        });
        let (finished, done) = oneshot::channel();
        // A leaked pipe reader must not hold up runtime shutdown when the host exits.
        std::thread::spawn(move || {
            let result = (|| -> io::Result<()> {
                let stdout = io::stdout();
                let mut stdout = stdout.lock();
                while let Some(Line { text: mut line, receipt, answer, media: _permit }) = receiver.blocking_recv() {
                    line.push('\n');
                    let written = stdout.write_all(line.as_bytes()).and_then(|()| stdout.flush());
                    if written.is_ok()
                        && let Some(answer) = answer
                        && answer.receipt.is_some()
                    {
                        receipts.blocking_send(answer).map_err(|_| io::Error::other("the receipt writer stopped"))?;
                    }
                    if let Some(receipt) = receipt {
                        let _ = receipt.send(match &written {
                            Ok(()) => Ok(()),
                            Err(error) => Err(error.to_string()),
                        });
                    }
                    written?;
                }
                Ok(())
            })();
            let _ = finished.send(result);
        });
        let writer = tokio::spawn(async move {
            let written = done.await.map_err(io::Error::other)?;
            acknowledge.await.map_err(io::Error::other)?;
            written
        });
        (Self { sender }, writer)
    }

    // The queue owns the collection until the write finishes. Cancelling
    // the tool task cannot release words while their response still writes.
    pub async fn send_answer(
        &self,
        message: serde_json::Value,
        mut answer: crate::answer::Answer,
        media: Option<tokio::sync::OwnedSemaphorePermit>,
        codex: bool,
    ) -> Result<(), String> {
        // Obtain a queue slot before making the second, serialized copy.
        let slot = self.sender.reserve().await.map_err(|error| error.to_string())?;
        // Only the receipt is needed after serialization.
        answer.content.clear();
        answer.facts = None;
        answer.source = None;
        let (text, delivered) = encode(&message, if codex { 8 << 20 } else { 16 << 20 });
        drop(message);
        let (written, receipt) = oneshot::channel();
        slot.send(Line { text, receipt: Some(written), answer: delivered.then_some(answer), media });
        receipt.await.map_err(|error| error.to_string())?
    }

    pub async fn send(&self, message: &serde_json::Value) {
        if let Ok(slot) = self.sender.reserve().await {
            let (text, _) = encode(message, 8 << 20);
            slot.send(Line { text, receipt: None, answer: None, media: None });
        }
    }

    pub async fn closed(&self) {
        self.sender.closed().await;
    }

    /// A deferred list change is not a reason to keep stdout open after EOF.
    pub fn delayed(&self) -> impl FnOnce() -> Option<Self> + Send + 'static {
        let weak = self.sender.downgrade();
        move || weak.upgrade().map(|sender| Self { sender })
    }
}
