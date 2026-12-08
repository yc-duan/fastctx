//! One process spoken to in JSON-RPC over the stdio transport, one message a
//! line each way on its standard input and output: an ACP agent, or an MCP
//! server.
//!
//! The process is the authority for its lifetime. Everything it wrote before
//! it exited reaches the receiver first, then `Inbound::Exited`, which hands
//! over the requests still waiting so the receiver answers them in order.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fastctx_platform::Child;
use fastctx_platform::sync::Mutex;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

/// Where what a connection has to say for a log goes.
pub type Log = Arc<dyn Fn(String) + Send + Sync>;

/// The longest line taken from an agent. A history replayed with images can
/// be large; a line past this ends the connection rather than memory.
const LINE_LIMIT: usize = 512 << 20;

/// How long the output an agent wrote before it exited may take to be read:
/// a program it started can hold the pipe open after it is gone.
const DRAIN: Duration = Duration::from_secs(10);

/// How much of one line of the agent's standard error is logged.
const ERROR_LINE: usize = 2000;

/// What the agent says that is not the answer to a request someone awaits.
#[derive(Debug)]
pub enum Inbound {
    Notification {
        method: String,
        params: Value,
    },
    /// It asks something of the client.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    /// The answer to a request, in order with what the agent wrote before
    /// it: handed to `waiter`, or, for a request sent with `send_request`,
    /// left to the receiver by its id.
    Response {
        id: u64,
        waiter: Option<oneshot::Sender<Result<Value, Unanswered>>>,
        answer: Result<Value, Unanswered>,
    },
    /// The process exited, as `why` says; nothing more comes. `waiting` are
    /// the awaited requests it never answered and `unrouted` the ids of the
    /// others: whether it acted on them is not known.
    Exited {
        why: String,
        waiting: Vec<oneshot::Sender<Result<Value, Unanswered>>>,
        unrouted: Vec<u64>,
    },
}

/// Ends the agent when the thread holding this faults: a pipe no longer
/// served would leave it, and everything waiting on it, stuck; its exit
/// ends what waited.
struct EndsOnFault(Arc<Child>);

impl Drop for EndsOnFault {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.0.kill();
        }
    }
}

/// Why a request has no answer.
#[derive(Clone, Debug)]
pub enum Unanswered {
    /// It answered with an error.
    Rpc { code: i64, message: String, data: Value },
    /// The request never reached it.
    Refused(String),
    /// It stopped, or did not answer in time, while the request waited:
    /// whether it acted on it is not known.
    Stopped(String),
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unanswered::Refused(why) | Unanswered::Stopped(why) => f.write_str(why),
            Unanswered::Rpc { message, .. } => f.write_str(message),
        }
    }
}

enum Waiting {
    Awaited(oneshot::Sender<Result<Value, Unanswered>>),
    Routed,
}

#[derive(Default)]
struct Pending {
    waiting: HashMap<u64, Waiting>,
    /// Why it stopped, once it has.
    stopped: Option<String>,
}

pub struct Connection {
    name: String,
    child: Arc<Child>,
    process: Option<fastctx_types::ProcessIdentity>,
    lines: Mutex<Option<std::sync::mpsc::Sender<Line>>>,
    next: AtomicU64,
    pending: Arc<Mutex<Pending>>,
}

impl Connection {
    /// Starts `program` with `args` in `cwd` with exactly `env`. `name` names
    /// it in what is logged and said, such as `Antigravity`. The receiver
    /// gets everything it says other than awaited answers, ending with
    /// `Inbound::Exited`.
    pub fn spawn(
        program: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(OsString, OsString)],
        name: &str,
        log: Log,
    ) -> io::Result<(Arc<Self>, mpsc::UnboundedReceiver<Inbound>)> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let mut child = Child::spawn(program, &args, cwd, env)?;
        let stdin = child.stdin.take().expect("piped at spawn");
        let stdout = child.stdout.take().expect("piped at spawn");
        let stderr = child.stderr.take().expect("piped at spawn");
        let child = Arc::new(child);
        let pending = Arc::new(Mutex::new(Pending::default()));
        let (inbound, receiver) = mpsc::unbounded_channel();
        let (lines, outgoing) = std::sync::mpsc::channel::<Line>();
        let started = (|| {
            // An agent that can no longer be written to, or read from, is
            // ended: what waited on it ends with its exit.
            let (writer_name, writer_log, written) = (name.to_string(), log.clone(), child.clone());
            std::thread::Builder::new().name(format!("{name} input")).spawn(move || {
                let _ends = EndsOnFault(written.clone());
                if write_lines(stdin, outgoing, &writer_name, &writer_log) {
                    let _ = written.kill();
                }
            })?;
            let (error_name, error_log, erring) = (name.to_string(), log.clone(), child.clone());
            std::thread::Builder::new().name(format!("{name} errors")).spawn(move || {
                let _ends = EndsOnFault(erring);
                read_errors(stderr, &error_name, &error_log)
            })?;
            let (read_done, read_finished) = std::sync::mpsc::channel::<()>();
            let (routed, reports, reader_name, reader_log, read_from) =
                (pending.clone(), inbound.clone(), name.to_string(), log.clone(), child.clone());
            std::thread::Builder::new().name(format!("{name} output")).spawn(move || {
                let _ends = EndsOnFault(read_from.clone());
                read_lines(stdout, &routed, &reports, &reader_name, &reader_log);
                let _ = read_done.send(());
                let _ = read_from.kill();
            })?;
            let (watched, ended, exit_name) = (child.clone(), pending.clone(), name.to_string());
            std::thread::Builder::new().name(format!("{name} exit")).spawn(move || {
                let status = watched.wait();
                // Whatever it started goes with it.
                let _ = watched.kill();
                let _ = read_finished.recv_timeout(DRAIN);
                let why = match status {
                    Ok(status) => status.to_string(),
                    Err(error) => format!("its exit could not be watched: {error}"),
                };
                let (waiting, unrouted) = {
                    let mut pending = ended.lock();
                    pending.stopped = Some(format!("{exit_name} stopped ({why})"));
                    let mut waiting = Vec::new();
                    let mut unrouted = Vec::new();
                    for (id, waiter) in pending.waiting.drain() {
                        match waiter {
                            Waiting::Awaited(waiter) => waiting.push(waiter),
                            Waiting::Routed => unrouted.push(id),
                        }
                    }
                    (waiting, unrouted)
                };
                let _ = inbound.send(Inbound::Exited { why, waiting, unrouted });
            })?;
            Ok::<_, io::Error>(())
        })();
        if let Err(error) = started {
            let _ = child.kill();
            return Err(error);
        }
        let process = fastctx_platform::identity_of(child.pid()).unwrap_or_else(|error| {
            log(format!("identifying the {name} process: {error}"));
            None
        });
        let connection = Arc::new(Self {
            name: name.to_string(),
            child,
            process,
            lines: Mutex::new(Some(lines)),
            next: AtomicU64::new(1),
            pending,
        });
        Ok((connection, receiver))
    }

    pub fn pid(&self) -> u32 {
        self.child.pid()
    }

    pub fn process(&self) -> Option<fastctx_types::ProcessIdentity> {
        self.process.clone()
    }

    /// Sends a request and waits for its answer, at most `within` when given.
    pub async fn ask(&self, method: &str, params: Value, within: Option<Duration>) -> Result<Value, Unanswered> {
        self.asking(method, params, within, false).await
    }

    /// As `ask`, for a request the other side is told to give up
    /// (`notifications/cancelled`, as MCP has it) where its answer stops
    /// being awaited before it comes: its caller went away, or `within`
    /// passed.
    pub async fn ask_cancelling(
        &self,
        method: &str,
        params: Value,
        within: Option<Duration>,
    ) -> Result<Value, Unanswered> {
        self.asking(method, params, within, true).await
    }

    async fn asking(
        &self,
        method: &str,
        params: Value,
        within: Option<Duration>,
        cancelling: bool,
    ) -> Result<Value, Unanswered> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        self.wait_for(id, Waiting::Awaited(answer))?;
        struct Forget<'a> {
            connection: &'a Connection,
            id: u64,
            cancelling: bool,
        }
        impl Drop for Forget<'_> {
            fn drop(&mut self) {
                // Still waiting: its answer has not come.
                let waiting = self.connection.pending.lock().waiting.remove(&self.id).is_some();
                if waiting && self.cancelling {
                    let _ = self.connection.notify(
                        "notifications/cancelled",
                        json!({ "requestId": self.id, "reason": "its answer is no longer awaited" }),
                    );
                }
            }
        }
        let _forget = Forget { connection: self, id, cancelling };
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }), id)?;
        let stopped = || Unanswered::Stopped(format!("{} stopped", self.name));
        match within {
            Some(within) => {
                let _outside = fastctx_platform::doing::waiting_outside(format!("{}'s {method}", self.name), within);
                match tokio::time::timeout(within, answered).await {
                    Ok(answer) => answer.unwrap_or_else(|_| Err(stopped())),
                    Err(_) => Err(Unanswered::Stopped(format!(
                        "{} did not answer {method} within {} s",
                        self.name,
                        within.as_secs()
                    ))),
                }
            }
            None => answered.await.unwrap_or_else(|_| Err(stopped())),
        }
    }

    /// Sends a request whose answer comes to the receiver as an
    /// `Inbound::Response` without a waiter; returns its id, and what says
    /// once it is written to the agent.
    pub fn send_request(&self, method: &str, params: Value) -> Result<(u64, Written), Unanswered> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.wait_for(id, Waiting::Routed)?;
        let (written, writing) = oneshot::channel();
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.send_line(&message, Some(written)).map_err(|why| {
            self.pending.lock().waiting.remove(&id);
            Unanswered::Refused(why)
        })?;
        Ok((id, Written(writing)))
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    /// Answers one of its requests.
    pub fn answer(&self, id: &Value, result: Value) -> Result<(), String> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    /// Answers one of its requests with an error.
    pub fn refuse(&self, id: &Value, code: i64, message: &str) -> Result<(), String> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
    }

    /// Closes its standard input, which an ACP agent takes as the end of the
    /// connection; its exit is reported as usual.
    pub fn close(&self) {
        self.lines.lock().take();
    }

    /// Ends it and everything it started; its exit is reported as usual.
    pub fn kill(&self) {
        let _ = self.child.kill();
    }

    /// Takes it for stopped where its exit went untold: requests waiting
    /// on it end with `why`, and later ones are refused.
    pub fn abandon(&self, why: &str) {
        let waiting: Vec<Waiting> = {
            let mut pending = self.pending.lock();
            pending.stopped.get_or_insert_with(|| why.to_string());
            pending.waiting.drain().map(|(_, waiter)| waiter).collect()
        };
        for waiter in waiting {
            if let Waiting::Awaited(waiter) = waiter {
                let _ = waiter.send(Err(Unanswered::Stopped(why.to_string())));
            }
        }
    }

    fn wait_for(&self, id: u64, waiting: Waiting) -> Result<(), Unanswered> {
        let mut pending = self.pending.lock();
        if let Some(reason) = &pending.stopped {
            return Err(Unanswered::Refused(reason.clone()));
        }
        pending.waiting.insert(id, waiting);
        Ok(())
    }

    fn write(&self, message: &Value, id: u64) -> Result<(), Unanswered> {
        self.send(message).map_err(|why| {
            self.pending.lock().waiting.remove(&id);
            Unanswered::Refused(why)
        })
    }

    fn send(&self, message: &Value) -> Result<(), String> {
        self.send_line(message, None)
    }

    fn send_line(&self, message: &Value, written: Option<oneshot::Sender<()>>) -> Result<(), String> {
        if let Some(reason) = &self.pending.lock().stopped {
            return Err(reason.clone());
        }
        let text = serde_json::to_string(message).expect("JSON values serialize");
        match self.lines.lock().as_ref() {
            Some(lines) => lines.send(Line { text, written }).map_err(|_| format!("{}'s input closed", self.name)),
            None => Err(format!("{}'s input is closed", self.name)),
        }
    }
}

/// A line for the agent, and who waits to hear it was written.
struct Line {
    text: String,
    written: Option<oneshot::Sender<()>>,
}

/// Whether a request was written to the agent, and flushed.
pub struct Written(oneshot::Receiver<()>);

impl Written {
    /// True once written; false where the process went before it was.
    pub async fn wait(self) -> bool {
        self.0.await.is_ok()
    }
}

/// Writes each line as it comes until the lines end; whether writing failed.
fn write_lines(stdin: io::PipeWriter, lines: std::sync::mpsc::Receiver<Line>, name: &str, log: &Log) -> bool {
    let mut stdin = io::BufWriter::new(stdin);
    for line in lines {
        let written =
            stdin.write_all(line.text.as_bytes()).and_then(|()| stdin.write_all(b"\n")).and_then(|()| stdin.flush());
        if let Err(error) = written {
            log(format!("writing to {name}: {error}"));
            return true;
        }
        if let Some(written) = line.written {
            let _ = written.send(());
        }
    }
    false
}

fn read_errors(stderr: io::PipeReader, name: &str, log: &Log) {
    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => return,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end();
                if !text.is_empty() {
                    let shown: String = text.chars().take(ERROR_LINE).collect();
                    log(format!("{name}: {shown}"));
                }
            }
            Err(error) => {
                log(format!("reading {name}'s errors: {error}"));
                return;
            }
        }
    }
}

fn read_lines(
    stdout: io::PipeReader,
    pending: &Mutex<Pending>,
    inbound: &mpsc::UnboundedSender<Inbound>,
    name: &str,
    log: &Log,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut reader).take(LINE_LIMIT as u64 + 1).read_until(b'\n', &mut line) {
            Ok(0) => return,
            Ok(_) if line.len() > LINE_LIMIT => {
                log(format!("{name} wrote a line of more than {LINE_LIMIT} bytes; the connection ends"));
                return;
            }
            Ok(_) => route(&line, pending, inbound, name, log),
            Err(error) => {
                log(format!("reading {name}'s output: {error}"));
                return;
            }
        }
    }
}

/// Hands one line the agent wrote to whoever waits for it.
fn route(line: &[u8], pending: &Mutex<Pending>, inbound: &mpsc::UnboundedSender<Inbound>, name: &str, log: &Log) {
    let text = String::from_utf8_lossy(line);
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let mut message: Value = match serde_json::from_str(text) {
        Ok(message) => message,
        Err(error) => {
            let shown: String = text.chars().take(ERROR_LINE).collect();
            log(format!("{name} wrote a line that is not JSON ({error}): {shown}"));
            return;
        }
    };
    // Taken out of the message, not copied: an answer may be megabytes.
    let method = message.get("method").and_then(Value::as_str).map(str::to_string);
    let params = message.get_mut("params").map(Value::take).unwrap_or(Value::Null);
    match (method, message.get_mut("id").map(Value::take)) {
        (Some(method), Some(id)) => {
            let _ = inbound.send(Inbound::Request { id, method, params });
        }
        (Some(method), None) => {
            let _ = inbound.send(Inbound::Notification { method, params });
        }
        (None, Some(id)) => {
            let Some(id) = id.as_u64() else { return };
            let Some(waiting) = pending.lock().waiting.remove(&id) else { return };
            let answer = match message.get_mut("error").map(Value::take) {
                Some(error) => Err(Unanswered::Rpc {
                    code: error.get("code").and_then(Value::as_i64).unwrap_or_default(),
                    data: error.get("data").cloned().unwrap_or(Value::Null),
                    message: error
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| error.to_string()),
                }),
                None => Ok(message.get_mut("result").map(Value::take).unwrap_or(Value::Null)),
            };
            let waiter = match waiting {
                Waiting::Awaited(waiter) => Some(waiter),
                Waiting::Routed => None,
            };
            let _ = inbound.send(Inbound::Response { id, waiter, answer });
        }
        (None, None) => {}
    }
}
