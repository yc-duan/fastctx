//! The files the World's mod and the node exchange for one Claude session,
//! in `<world>/claude/<session id>/` (the mod's side is `world.js`).
//!
//! The mod writes `session.json` when the session starts and one event file
//! per turn, tool use, hand-over and end, batching adjacent stream observations.
//! Each report is followed by a `.done` marker once it is whole, since
//! `$.fs.write` promises nothing about being atomic.
//! The node writes what it has for the session into `inbox/`, each file
//! whole before it appears; the mod says in an event which turn took it,
//! and writes a receipt so that it never hands it over again. The node asks
//! for a running turn to be stopped in `stop.json`.

use std::io;
use std::path::{Path, PathBuf};

use fastctx_platform::{Permissions, ensure_private_dir, publish, publish_new, publish_new_unsynced, publish_unsynced};
use fastctx_types::session::{
    Content, Happened, Health, HealthKind, Item, SessionEvent, ToolStatus, TurnEnd, TurnFacts, TurnHow, What,
};

use fastctx_types::usage::Usd;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod applied;
mod damaged;
pub use applied::{Vouched, compact as compact_applied};
pub use damaged::recover_readable;

/// Where the sessions' directories are.
pub fn sessions(world: &Path) -> PathBuf {
    world.join("claude")
}

/// What the mod says of its session when it starts.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Registration {
    pub session: String,
    /// One activation of this session's mod, retained across node restarts.
    #[serde(default)]
    pub instance: Option<String>,
    #[serde(default)]
    pub previous: Option<String>,
    #[serde(default)]
    pub at: Option<Timestamp>,
    #[serde(default)]
    pub process: Option<fastctx_types::ProcessIdentity>,
    /// The session's inbox address, for commands from its native shell.
    pub inbox_address: Option<String>,
    /// How the session was started: `cli`, `claude-vscode` and the like.
    pub entrypoint: Option<String>,
    /// The directory it was started in, as Claude Code says.
    #[serde(default)]
    pub cwd: Option<String>,
    pub model: Option<Value>,
    pub version: Option<Value>,
}

impl Registration {
    /// The model's name, as the session gave it.
    pub fn model_name(&self) -> Option<String> {
        match &self.model {
            Some(Value::String(model)) => Some(model.clone()),
            Some(Value::Object(model)) => model.get("id").and_then(Value::as_str).map(str::to_string),
            _ => None,
        }
    }

    pub fn version_text(&self) -> Option<String> {
        match &self.version {
            Some(Value::String(version)) => Some(version.clone()),
            Some(Value::Object(version)) => version.get("version").and_then(Value::as_str).map(str::to_string),
            _ => None,
        }
    }
}

/// The registration of the session in `directory`, once it is whole.
pub fn registration(directory: &Path) -> io::Result<Option<Registration>> {
    let path = directory.join("session.json");
    match std::fs::read(&path) {
        // Written by the mod in one go, but read while being written it can
        // be cut short; the next look reads it whole.
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Where Claude Code keeps the session's own record, as its hooks told the
/// mod (`transcript.json`); `None` while the mod has not said. The mod's file
/// interface empties the file before it writes it, so an empty one is read
/// as one not yet said.
pub fn transcript(directory: &Path) -> io::Result<Option<PathBuf>> {
    #[derive(Deserialize)]
    struct Place {
        path: PathBuf,
    }
    match fastctx_platform::disk::read(directory.join("transcript.json")) {
        Ok(bytes) if bytes.is_empty() => Ok(None),
        Ok(bytes) => serde_json::from_slice::<Place>(&bytes)
            .map(|place| Some(place.path))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, format!("transcript.json: {error}"))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Says where Claude Code keeps the session's own record, as the mod does
/// when its hooks tell it; for a session whose mod never could.
pub fn name_transcript(directory: &Path, path: &Path) -> io::Result<()> {
    let bytes = serde_json::to_vec(&serde_json::json!({ "path": path })).map_err(io::Error::other)?;
    publish(&directory.join("transcript.json"), &bytes, Permissions::Private)
}

/// The models a session's mod last observed its login to offer.
#[derive(Deserialize)]
struct Reading {
    at: Timestamp,
    #[serde(default = "available")]
    available: bool,
    models: Vec<fastctx_types::session::control::ModelOffer>,
}

fn available() -> bool {
    true
}

/// The model aliases the mod of the session in `directory` last observed
/// its login to offer, which hold while the session sleeps.
pub fn observed_aliases(directory: &Path) -> io::Result<Option<Vec<String>>> {
    Ok(super::control::read_mod::<Reading>(&directory.join("models.json"))?
        .filter(|reading| reading.available)
        .map(|reading| reading.models.into_iter().map(|model| model.id).collect()))
}

/// The model aliases each session's mod observed its login to offer, with
/// the session's transcript, which says whose login it is; newest first.
/// A session whose files cannot be read, as one its mod is writing, says
/// nothing: the others still do.
pub fn aliases(world: &Path) -> Vec<(PathBuf, Timestamp, Vec<String>)> {
    let mut readings = Vec::new();
    let Ok(entries) = std::fs::read_dir(sessions(world)) else { return readings };
    for entry in entries.flatten() {
        let directory = entry.path();
        let Ok(Some(reading)) = super::control::read_mod::<Reading>(&directory.join("models.json")) else { continue };
        if !reading.available {
            continue;
        }
        let Ok(Some(transcript)) = transcript(&directory) else { continue };
        let aliases: Vec<String> = reading.models.into_iter().map(|model| model.id).collect();
        readings.push((transcript, reading.at, aliases));
    }
    readings.sort_by(|(_, a, _), (_, b, _)| b.cmp(a));
    readings
}

/// What the mod reported, in the World's terms.
#[derive(Debug)]
pub enum Reported {
    Uncertain {
        ids: Vec<String>,
        text: String,
    },
    Happened(SessionEvent, Option<String>),
    /// The conversation ended, including /clear or resume within the process.
    Ended {
        reason: Option<String>,
        instance: Option<String>,
    },
    /// The mod handed these inbox files to the model, in `turn`.
    Handed {
        ids: Vec<String>,
        turn: String,
    },
    /// These inbox files were replaced by what came after them before they
    /// went in: they never will.
    Replaced {
        ids: Vec<String>,
    },
    /// Claude Code kept this record of the main conversation; its file has
    /// it only a moment later (`crate::claude::transcript`).
    Stored {
        uuid: String,
    },
    /// The stored record `uuid` ended the live thinking item `item` of
    /// `turn`; how long it took and what its request cost are on that record
    /// once the file has it (`crate::claude::thoughts`).
    Thought {
        uuid: String,
        turn: String,
        item: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
enum ModEvent {
    Agent {
        agent_id: String,
        report: Box<ModEvent>,
    },
    Batch {
        events: Vec<ModEvent>,
    },
    /// Claude Code kept the main conversation's record `uuid`.
    Stored {
        uuid: String,
    },
    /// The main conversation's record `uuid` ended the live thinking item
    /// `item` of `turn`.
    Thought {
        uuid: String,
        turn: String,
        item: String,
    },
    Session {
        at: Option<Timestamp>,
        #[serde(deserialize_with = "observed_happened")]
        happened: Happened,
    },
    ToolStored {
        at: Option<Timestamp>,
        turn: Option<String>,
        item: String,
        tool: String,
        input: Value,
        started_at: Timestamp,
        content: Value,
        failed: bool,
        declined: bool,
        #[serde(default)]
        cut: bool,
        #[serde(default, deserialize_with = "elapsed_milliseconds")]
        ms: Option<u64>,
        detail: Value,
    },
    Uncertain {
        deliveries: Vec<String>,
        text: String,
    },
    TurnStart {
        turn: Option<String>,
        at: Option<Timestamp>,
        #[serde(default)]
        activation: Option<String>,
    },
    TurnComplete {
        turn: Option<String>,
        at: Option<Timestamp>,
        aborted: bool,
        reason: Option<String>,
        refusal: Option<Refusal>,
        #[serde(default)]
        error: Option<Value>,
        #[serde(default, deserialize_with = "elapsed_milliseconds")]
        ms: Option<u64>,
        answer: Option<String>,
        #[serde(default)]
        streamed: bool,
        /// What the turn cost by Claude Code's own cost ledger, in dollars:
        /// how much the session's total rose over it.
        #[serde(default)]
        spent: Option<f64>,
    },
    /// A tool use began: its arguments, as the tool receives them.
    ToolStart {
        turn: Option<String>,
        at: Option<Timestamp>,
        item: Option<String>,
        tool: Option<String>,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        started_at: Option<Timestamp>,
    },
    /// A tool use ended: what it gave back, as the model reads it.
    ToolEnd {
        turn: Option<String>,
        at: Option<Timestamp>,
        item: Option<String>,
        tool: Option<String>,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        output: Vec<Content>,
        failed: bool,
        #[serde(default)]
        declined: bool,
        #[serde(default, deserialize_with = "elapsed_milliseconds")]
        ms: Option<u64>,
    },
    Trouble {
        at: Option<Timestamp>,
        file: Option<String>,
        text: Option<String>,
    },
    SessionEnd {
        reason: Option<String>,
        #[serde(default)]
        instance: Option<String>,
    },
    StopFailed {
        at: Option<Timestamp>,
        turn: Option<String>,
        text: Option<String>,
    },
    /// Words waited in a running turn past the end of `calls` of its tool
    /// calls and went in only when a turn of their own took them.
    Late {
        at: Option<Timestamp>,
        deliveries: Vec<String>,
        calls: u32,
    },
    Handed {
        deliveries: Vec<String>,
        turn: Option<String>,
    },
    Replaced {
        deliveries: Vec<String>,
    },
}

// Claude uses its wall clock for some durations. A clock correction can
// invalidate that measurement without invalidating the terminal event.
fn elapsed_milliseconds<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u64>, D::Error> {
    Ok(Option::<serde_json::Number>::deserialize(input)?.and_then(|number| number.as_u64()))
}

fn observed_happened<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Happened, D::Error> {
    let mut value = Value::deserialize(input)?;
    let duration = match value["event"].as_str() {
        Some("turn_ended") => value.pointer_mut("/end/duration_ms"),
        Some("changed") if value["change"]["kind"] == "agent_ended" => value.pointer_mut("/change/end/duration_ms"),
        _ => None,
    };
    if let Some(duration) = duration
        && duration.is_number()
        && duration.as_u64().is_none()
    {
        *duration = Value::Null;
    }
    serde_json::from_value(value).map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
struct Refusal {
    category: Option<String>,
    explanation: Option<String>,
}

/// A source report remains present until every translated event is durable.
pub struct Report {
    pub name: String,
    pub events: Vec<Reported>,
    /// The earliest report its mod had named and not yet written whole when
    /// it made this one: every report named before it is on disk or applied.
    pub floor: Option<String>,
}

/// Whether the report `name` of the session in `directory` was applied.
pub fn was_applied(directory: &Path, name: &str) -> io::Result<bool> {
    applied::has(directory, name)
}

/// Lets go of an applied report. The caller has taken what applying it
/// changed to the disk first; the marker itself does not wait for the disk,
/// as a marker a lost power takes only has the report applied again, which
/// its records know (`applied`).
///
/// `filed`: whether the mod may have written this report to its files too
/// (it came from them, or the session wrote files lately); otherwise there
/// is nothing of it there to take away, and nothing is looked for.
pub fn acknowledge(directory: &Path, name: &str, filed: bool) -> io::Result<()> {
    let applied = directory.join("applied");
    let marker = applied.join(name);
    // The directory is made the first time it is missing, not asked after
    // for every report.
    let marked = match fastctx_platform::mark_new(&marker) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            ensure_private_dir(&applied)?;
            fastctx_platform::mark_new(&marker)
        }
        marked => marked,
    };
    match marked {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    if !filed {
        return Ok(());
    }
    super::accounting::clean(directory, name.as_ref())?;
    let path = directory.join("events").join(name);
    remove(&path)?;
    remove(&path.with_extension("done"))?;
    match std::fs::remove_dir_all(path.with_extension("parts")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether the mod left anything in the session's files to take: a report in
/// `events/` or an accounting receipt in `accounting/`. A session whose mod
/// hands its reports over on the channel usually has neither, and is not
/// read through for nothing (`harvest`).
pub fn written(directory: &Path) -> io::Result<bool> {
    for place in ["events", "accounting"] {
        match std::fs::read_dir(directory.join(place)) {
            Ok(mut entries) => {
                // The mod's own markers (`.created`) start with a dot.
                if entries.any(|entry| entry.is_ok_and(|entry| !entry.file_name().to_string_lossy().starts_with('.'))) {
                    return Ok(true);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

/// Takes every whole event the mod wrote, oldest first. An event that
/// cannot be read is moved to `damaged/` and said in the problems; the
/// first without its marker blocks later reports until its write completes.
pub fn harvest(directory: &Path) -> io::Result<(Vec<Report>, Vec<String>)> {
    let (reported, problems, _) = Harvest::default().read(directory, usize::MAX)?;
    Ok((reported, problems))
}

/// File names left by a bounded read. The session reader keeps this
/// cursor only after applying the entire preceding page. Dropping it
/// (including on error or cancellation) simply rescans the directory.
#[derive(Default)]
pub struct Harvest {
    names: Vec<String>,
}

impl Harvest {
    pub fn pending(&self) -> bool {
        !self.names.is_empty()
    }

    pub fn page(&mut self, directory: &Path) -> io::Result<(Vec<Report>, Vec<String>, bool)> {
        self.read(directory, 32)
    }

    fn read(&mut self, directory: &Path, limit: usize) -> io::Result<(Vec<Report>, Vec<String>, bool)> {
        let events = directory.join("events");
        let resumed = self.pending();
        let mut problems = Vec::new();
        if !resumed {
            problems = super::accounting::promote(directory, false)?;
            let entries = match std::fs::read_dir(&events) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), problems, false)),
                Err(error) => return Err(error),
            };
            for entry in entries {
                if let Ok(name) = entry?.file_name().into_string()
                    && name.ends_with(".json")
                {
                    self.names.push(name);
                }
            }
            // The mod pads both time and counter. Pop the oldest first.
            self.names.sort_unstable_by(|a, b| b.cmp(a));
        }
        let mut reported = Vec::new();
        let mut earlier = std::collections::HashSet::new();
        let mut bytes_read = 0_usize;
        while let Some(name) = self.names.last() {
            if reported.len() == limit || (limit != usize::MAX && bytes_read >= 2 << 20) {
                return Ok((reported, problems, true));
            }
            if applied::has(directory, name)? {
                acknowledge(directory, name, true)?;
                self.names.pop();
                continue;
            }
            let path = events.join(name);
            let done = path.with_extension("done");
            if !done.try_exists()? {
                break;
            }
            match read_after(&path, &|prior| earlier.contains(prior)).map(|(bytes, floor)| {
                bytes_read = bytes_read.saturating_add(bytes.len());
                (serde_json::from_slice::<ModEvent>(&bytes), floor)
            }) {
                Ok((Ok(event), floor)) => {
                    let at = Timestamp::try_from(path.metadata()?.modified()?).map_err(io::Error::other)?;
                    reported.push(Report { name: name.clone(), events: translate(event, at), floor });
                    earlier.insert(name.clone());
                }
                Ok((Err(error), _)) => {
                    let damaged = directory.join("damaged");
                    ensure_private_dir(&damaged)?;
                    fastctx_platform::owned_directory::move_to(&path, &damaged.join(name))?;
                    let parts = path.with_extension("parts");
                    if parts.try_exists()? {
                        fastctx_platform::owned_directory::move_to(
                            &parts,
                            &damaged.join(parts.file_name().expect("event parts")),
                        )?;
                    }
                    remove(&done)?;
                    problems.push(format!("{} could not be read and was set aside: {error}", path.display()));
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => {
                    problems.push(format!("{} could not be read: {error}", path.display()));
                    break;
                }
            }
            self.names.pop();
        }
        // A blocked prefix needs a new listing: an earlier dependency may
        // arrive. Drain new arrivals before admitting a channel handover.
        let rescan = resumed && self.names.is_empty();
        self.names = Vec::new();
        Ok((reported, problems, rescan))
    }
}

/// A report its mod handed over on the loopback channel (the node's
/// `claude::channel`) rather than as a file, read as `harvest` reads a file
/// of it: under the same name, once every report it names as written before
/// it has been applied; `WouldBlock` until then.
/// `earlier` says which names came before it in the same handing over.
pub fn received(
    directory: &Path,
    name: &str,
    value: Value,
    at: Timestamp,
    earlier: &dyn Fn(&str) -> bool,
) -> io::Result<Report> {
    if !applied::ordered(name) {
        return Err(io::Error::other(format!("{name} is not a report's name")));
    }
    let floor = dependencies(directory, &value, earlier)?;
    let event = serde_json::from_value::<ModEvent>(value).map_err(io::Error::other)?;
    Ok(Report { name: name.to_string(), events: translate(event, at), floor })
}

/// The writer is known dead: a complete JSON report no longer needs its
/// final marker to distinguish it from an in-progress write.
pub fn recover_reports(directory: &Path) -> io::Result<Vec<String>> {
    let mut problems = super::accounting::promote(directory, true)?;
    let entries = match std::fs::read_dir(directory.join("events")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(problems),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "json") || path.with_extension("done").exists() {
            continue;
        }
        match read_report(&path)
            .and_then(|(bytes, _)| serde_json::from_slice::<ModEvent>(&bytes).map_err(io::Error::other))
        {
            Ok(_) => publish(&path.with_extension("done"), b"", Permissions::Private)?,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => problems.push(format!("{} was incomplete when its host exited: {error}", path.display())),
        }
    }
    Ok(problems)
}

pub(super) fn checked_report(path: &Path) -> io::Result<Vec<u8>> {
    let (bytes, _) = read_report(path)?;
    serde_json::from_slice::<ModEvent>(&bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

/// A report's bytes and the floor it declares, once every report it names as
/// written before it has been applied.
fn read_report(path: &Path) -> io::Result<(Vec<u8>, Option<String>)> {
    read_after(path, &|_| false)
}

fn read_after(path: &Path, earlier: &dyn Fn(&str) -> bool) -> io::Result<(Vec<u8>, Option<String>)> {
    let mut bytes = std::fs::read(path)?;
    let mut value: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    if let Some(parts) = value.get("parts").and_then(Value::as_u64) {
        bytes.clear();
        for index in 0..parts {
            bytes.extend(std::fs::read(path.with_extension("parts").join(index.to_string()))?);
        }
        value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    }
    let session = path.parent().and_then(Path::parent).expect("an event is inside a session");
    let floor = dependencies(session, &value, earlier)?;
    Ok((bytes, floor))
}

/// The floor a report declares, once every report it names as written
/// before it has been applied in the session `directory`, or is `earlier`
/// in the same handing over; `WouldBlock` until then.
fn dependencies(directory: &Path, value: &Value, earlier: &dyn Fn(&str) -> bool) -> io::Result<Option<String>> {
    if let Some(pending) = value.get("pending").and_then(Value::as_array) {
        for name in pending {
            let name = name.as_str().ok_or_else(|| io::Error::other("invalid report dependency"))?;
            if Path::new(name).file_name().is_none_or(|file| file != name) {
                return Err(io::Error::other("invalid report dependency path"));
            }
            if !earlier(name) && !applied::has(directory, name)? {
                return Err(io::ErrorKind::WouldBlock.into());
            }
        }
    }
    Ok(value.get("floor").and_then(Value::as_str).filter(|name| applied::ordered(name)).map(str::to_string))
}

fn translate(event: ModEvent, recorded_at: Timestamp) -> Vec<Reported> {
    let happened = |at: Option<Timestamp>, happened| {
        Reported::Happened(SessionEvent { at: at.unwrap_or(recorded_at), happened }, None)
    };
    let turn_of = |turn: Option<String>| turn.unwrap_or_default();
    match event {
        ModEvent::Agent { agent_id, report } => translate(*report, recorded_at)
            .into_iter()
            .filter_map(|report| {
                if let Reported::Happened(event, _) = report {
                    Some(Reported::Happened(
                        SessionEvent {
                            at: event.at,
                            happened: Happened::Changed {
                                turn: None,
                                change: fastctx_types::session::SessionChange::AgentEvent {
                                    agent_id: agent_id.clone(),
                                    happened: Box::new(event.happened),
                                },
                            },
                        },
                        None,
                    ))
                } else {
                    None
                }
            })
            .collect(),
        ModEvent::Batch { events } => events.into_iter().flat_map(|event| translate(event, recorded_at)).collect(),
        ModEvent::Stored { uuid } => vec![Reported::Stored { uuid }],
        ModEvent::Thought { uuid, turn, item } => vec![Reported::Thought { uuid, turn, item }],
        ModEvent::Session { at, happened: observed } => vec![happened(at, observed)],
        ModEvent::ToolStored {
            at,
            turn,
            item,
            tool,
            input,
            started_at,
            content,
            failed,
            declined,
            cut,
            ms,
            detail,
        } => {
            let status = if declined {
                ToolStatus::Declined
            } else if failed {
                ToolStatus::Failed
            } else if cut {
                ToolStatus::Cut
            } else {
                ToolStatus::Done
            };
            let output = super::content::content(&content);
            let tool = super::tools::tool(&tool, input, output, status, ms);
            let item = Item {
                draft: None,
                id: item,
                started_at: Some(started_at),
                detail: Some(detail),
                what: What::Tool(Box::new(tool)),
            };
            vec![happened(at, Happened::Finished { turn: turn_of(turn), item })]
        }
        ModEvent::Uncertain { deliveries, text } => vec![Reported::Uncertain { ids: deliveries, text }],
        ModEvent::TurnStart { turn, at, activation } => vec![Reported::Happened(
            SessionEvent { at: at.unwrap_or(recorded_at), happened: Happened::TurnStarted { turn: turn_of(turn) } },
            activation,
        )],
        ModEvent::TurnComplete { turn, at, aborted, reason, refusal, error, ms, answer, streamed, spent } => {
            let turn = turn_of(turn);
            let mut reported = Vec::new();
            // Legacy mod reports had no completed blocks. Never manufacture
            // a second message from the host's trimmed summary of a stream.
            if !streamed && let Some(text) = &answer {
                let item = Item {
                    draft: None,
                    id: format!("{turn}-answer"),
                    started_at: None,
                    detail: None,
                    what: What::Message { text: text.clone() },
                };
                reported.push(happened(at, Happened::Finished { turn: turn.clone(), item }));
            }
            // A refusal says so, apart from any other error of its shape, and
            // whatever else the turn kept to tell of it.
            let refused = refusal.is_some() || reason.as_deref() == Some("refusal");
            let mut error = error.or_else(|| {
                refusal.as_ref().map(|refusal| {
                    serde_json::json!({
                        "category": refusal.category.as_deref().unwrap_or("refusal"), "message": refusal.explanation,
                    })
                })
            });
            if refused {
                match &mut error {
                    Some(serde_json::Value::Object(told)) => {
                        told.insert("refusal".into(), serde_json::Value::Bool(true));
                    }
                    told => {
                        let message = told.take().map(|other| other.to_string());
                        *told = Some(serde_json::json!({"category": "refusal", "message": message, "refusal": true}));
                    }
                }
            }
            // Cancellation determines how the turn ended, even when it also carries a diagnostic.
            let how = match reason.as_deref() {
                _ if aborted => TurnHow::Interrupted,
                Some("aborted") => TurnHow::Interrupted,
                _ if error.is_some() => TurnHow::Failed,
                Some("answer") | None => TurnHow::Completed,
                Some("refusal" | "error") => TurnHow::Failed,
                Some(other) => TurnHow::Other(other.to_string()),
            };
            let reason = match refusal {
                Some(Refusal { category: Some(category), explanation: Some(explanation) }) => {
                    Some(format!("{category}: {explanation}"))
                }
                Some(Refusal { category, explanation }) => explanation.or(category).or(reason),
                // How the turn ended says these already.
                None if matches!(reason.as_deref(), Some("answer" | "aborted")) => None,
                None => reason,
            };
            // The rest of what the turn took the node has from each request.
            let facts = spent
                .and_then(Usd::from_dollars)
                .map(|cost| Box::new(TurnFacts { cost: Some(cost), ..TurnFacts::default() }));
            let reason = error.as_ref().and_then(|error| error["message"].as_str()).map(str::to_owned).or(reason);
            let end = TurnEnd { facts, error, how, reason, duration_ms: ms, last_message: answer };
            reported.push(happened(at, Happened::TurnEnded { turn, end }));
            reported
        }
        ModEvent::ToolStart { turn, at, item, tool, input, started_at } => {
            let tool = super::tools::tool(&tool.unwrap_or_default(), input, Vec::new(), ToolStatus::Running, None);
            let item = Item {
                draft: None,
                id: item.unwrap_or_default(),
                started_at,
                detail: None,
                what: What::Tool(Box::new(tool)),
            };
            vec![happened(at, Happened::Began { turn: turn_of(turn), item })]
        }
        ModEvent::ToolEnd { turn, at, item, tool, input, output, failed, declined, ms } => {
            let status = match (declined, failed) {
                (true, _) => ToolStatus::Declined,
                (false, true) => ToolStatus::Failed,
                (false, false) => ToolStatus::Done,
            };
            let tool = super::tools::tool(&tool.unwrap_or_default(), input, output, status, ms);
            let item = Item {
                draft: None,
                id: item.unwrap_or_default(),
                started_at: None,
                detail: None,
                what: What::Tool(Box::new(tool)),
            };
            vec![happened(at, Happened::Finished { turn: turn_of(turn), item })]
        }
        ModEvent::Trouble { at, file, text } => {
            let text = format!(
                "the World's plugin could not hand over {}: {}",
                file.unwrap_or_default(),
                text.unwrap_or_default()
            );
            vec![happened(at, Happened::Health { turn: None, health: Health { kind: HealthKind::Error, text } })]
        }
        ModEvent::SessionEnd { reason, instance } => vec![Reported::Ended { reason, instance }],
        ModEvent::StopFailed { at, turn, text } => {
            let text = format!("the World's plugin could not stop the turn: {}", text.unwrap_or_default());
            vec![happened(at, Happened::Health { turn, health: Health { kind: HealthKind::Error, text } })]
        }
        ModEvent::Late { at, deliveries, calls } => {
            let text = format!(
                "{} sent to this session waited past {calls} finished tool call{} of a running turn and went in only \
                 at its end: the handover into a running turn did not happen",
                if deliveries.len() == 1 { "a message".to_string() } else { format!("{} messages", deliveries.len()) },
                if calls == 1 { "" } else { "s" },
            );
            vec![happened(at, Happened::Health { turn: None, health: Health { kind: HealthKind::Warning, text } })]
        }
        ModEvent::Handed { deliveries, turn } => vec![Reported::Handed { ids: deliveries, turn: turn_of(turn) }],
        ModEvent::Replaced { deliveries } => vec![Reported::Replaced { ids: deliveries }],
    }
}

/// Something for the session, as the mod reads it.
#[derive(Serialize)]
struct Inbox<'a> {
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<Timestamp>,
    text: &'a str,
    /// Words the user typed, which go in as the user's.
    as_user: bool,
    /// It goes in with the next turn and starts none; its kind, of which
    /// only the latest goes in (`Notice::along`).
    #[serde(skip_serializing_if = "Option::is_none")]
    along: Option<&'a str>,
    /// A job the user stopped, told after: the mod gives it to no turn
    /// running when it came, which may be the one stopped with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    after_stop: bool,
    /// What it replaces, handed over before and not yet in.
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    replaces: &'a [String],
}

/// How one thing goes into the session: as the user's words, or with the
/// next turn in place of what it replaces.
#[derive(Default)]
pub struct Delivering<'a> {
    pub at: Option<Timestamp>,
    pub as_user: bool,
    pub along: Option<&'a str>,
    /// A job the user stopped, told after (`Inbox::after_stop`).
    pub after_stop: bool,
    pub replaces: &'a [String],
}

/// Puts something in the session's inbox for its mod to hand over. The same
/// id twice is the same thing and is written once. Its files do not wait for
/// the disk: the node keeps on the disk that it handed this over before it
/// writes them, and hands over again at its start what a lost power took.
pub fn deliver(directory: &Path, id: &str, text: &str, how: Delivering<'_>) -> io::Result<()> {
    let Delivering { at, as_user, along, after_stop, replaces } = how;
    let inbox = directory.join("inbox");
    ensure_private_dir(&inbox)?;
    let mut bytes =
        serde_json::to_vec(&Inbox { id, at, text, as_user, along, after_stop, replaces }).expect("strings serialize");
    // Claude Code 2.1.287's fs API accepts at most 4 MiB per operation.
    const FILE_BYTES: usize = 4 * 1024 * 1024;
    if bytes.len() > FILE_BYTES {
        let parts = directory.join("inbox-parts").join(id);
        ensure_private_dir(&parts)?;
        let mut rest = text;
        let mut count = 0usize;
        while !rest.is_empty() {
            let mut end = rest.len().min(FILE_BYTES);
            while !rest.is_char_boundary(end) {
                end -= 1;
            }
            let part = &rest[..end];
            let path = parts.join(count.to_string());
            match publish_new_unsynced(&path, part.as_bytes(), Permissions::Private) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    if std::fs::read(&path)? != part.as_bytes() {
                        return Err(io::Error::other("a delivery changed under the same id"));
                    }
                }
                Err(error) => return Err(error),
            }
            rest = &rest[end..];
            count += 1;
        }
        let mut value = serde_json::json!({ "id": id, "text": "", "text_parts": count, "as_user": as_user });
        if let Some(at) = at {
            value["at"] = serde_json::to_value(at).map_err(io::Error::other)?;
        }
        if let Some(along) = along {
            value["along"] = along.into();
        }
        if after_stop {
            value["after_stop"] = true.into();
        }
        if !replaces.is_empty() {
            value["replaces"] = replaces.into();
        }
        bytes = serde_json::to_vec(&value).map_err(io::Error::other)?;
    }
    match publish_new_unsynced(&inbox.join(format!("{id}.json")), &bytes, Permissions::Private) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// Asks the mod to stop `turn`, if it is still the one running when the mod
/// looks.
pub fn stop(directory: &Path, turn: &str) -> io::Result<()> {
    let bytes = serde_json::to_vec(&serde_json::json!({ "turn": turn })).expect("strings serialize");
    // A stop is for the session running now: one a lost power takes went
    // with that session.
    publish_unsynced(&directory.join("stop.json"), &bytes, Permissions::Private)
}

pub fn acknowledge_handover(directory: &Path, ids: &[String], turn: &str) -> io::Result<()> {
    let receipts = directory.join("receipts");
    ensure_private_dir(&receipts)?;
    for id in ids {
        let id = fastctx_types::NoticeId::try_from(id.as_str()).map_err(io::Error::other)?;
        let bytes = serde_json::to_vec(&serde_json::json!({ "turn": turn })).map_err(io::Error::other)?;
        match publish_new(&receipts.join(id.as_str()), &bytes, Permissions::Private) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// The names of the receipts the mod wrote, a second durable copy of the
/// consuming-turn proof. Each is written once and never changes.
pub fn receipt_names(directory: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    let entries = match std::fs::read_dir(directory.join("receipts")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(names),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') {
            names.push(name);
        }
    }
    Ok(names)
}

/// The turn the receipt `name` says its input was taken into; none where it
/// names none, or is gone.
pub fn receipt(directory: &Path, name: &str) -> io::Result<Option<String>> {
    let bytes = match std::fs::read(directory.join("receipts").join(name)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    Ok(value.get("turn").and_then(Value::as_str).filter(|turn| !turn.is_empty()).map(str::to_string))
}

/// The ids the mod has handed over, but those `skip` names; their inbox
/// files and assembled parts are gone once this returns. Receipts remain as
/// duplicate-delivery proof.
pub fn handed_over(directory: &Path, skip: impl Fn(&str) -> bool) -> io::Result<Vec<String>> {
    let receipts = directory.join("receipts");
    let mut ids = Vec::new();
    let entries = match std::fs::read_dir(&receipts) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(ids),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || skip(&name) {
            continue;
        }
        remove(&directory.join("inbox").join(format!("{name}.json")))?;
        let parts = directory.join("inbox-parts").join(&name);
        match std::fs::read_dir(&parts) {
            Ok(entries) => {
                for part in entries {
                    let part = part?;
                    if part.file_name().to_str().is_some_and(|name| name.parse::<usize>().is_ok()) {
                        remove(&part.path())?;
                    }
                }
                std::fs::remove_dir(&parts)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        // Keep the receipt across mod reload and duplicate delivery.
        ids.push(name);
    }
    Ok(ids)
}

/// Whether anything handed to the session waits to be handed over.
pub fn waiting(directory: &Path) -> io::Result<bool> {
    match std::fs::read_dir(directory.join("inbox")) {
        Ok(mut entries) => Ok(entries.any(|entry| entry.is_ok_and(|entry| entry.file_name() != ".created"))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
