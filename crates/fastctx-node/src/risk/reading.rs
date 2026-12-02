//! A holder's reading of the archive of a conversation sealed on a machine
//! (`agent-pause-risk-control`): asked of that machine as the
//! account the holder chose, judged by its door and again here, and read
//! from the archive as it is asked for: the turn the event that sealed the
//! conversation was in, the five before it and the one after, a turn being
//! what follows each time the user spoke; what was attached is shown as a
//! placeholder. Nothing of it is kept anywhere else.

use super::{archive, hands, ledger, observe};
use crate::Node;
use crate::admission::Asker;
use fastctx_types::ResidentId;
use fastctx_types::access::{HubAccount, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::risk::{ArchiveRead, ArchiveShort};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many turns before the event's are shown, and after it.
const BEFORE: usize = 5;
const AFTER: usize = 1;
/// The most of the archived records one reading carries: past it, turns are
/// left out from the earliest.
const READ_AT_MOST: usize = 8 << 20;
/// What stands for anything attached.
const PLACEHOLDER: &str = "[attachment not shown]";

/// Reads, as `by`, the archive of the conversation `resident` sealed on
/// `machine`.
pub(crate) async fn read(
    node: &Arc<Node>,
    machine: Written,
    resident: ResidentId,
    by: HubAccount,
) -> Result<ArchiveRead, Failure> {
    if node.is_here(&machine) {
        hands::holds(node, &by, None)?;
        return here(node, resident).await;
    }
    let link = node
        .locate(&machine)?
        .into_iter()
        .find(|link| link.membership().id == by.hub)
        .ok_or_else(|| Failure::not_run(format!("{machine} is not on the network of {}", by.account)))?;
    let answered = link
        .call(&machine.name, &by.account, Purpose::Hands, RemoteCall::RiskArchive { resident })
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
    match answered? {
        RemoteReply::RiskArchive(read) => Ok(*read),
        _ => Err(Failure::new(format!("{machine} answered something other than an archive"))),
    }
}

/// Answers a holder's reading from another machine, let in by the door,
/// judged again here as `hands` judges a pausing.
pub(crate) async fn answer(node: &Arc<Node>, asker: &Asker, resident: ResidentId) -> Result<RemoteReply, Failure> {
    let by = HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
    hands::holds(node, &by, Some(&asker.machine))?;
    here(node, resident).await.map(|read| RemoteReply::RiskArchive(Box::new(read)))
}

async fn here(node: &Arc<Node>, resident: ResidentId) -> Result<ArchiveRead, Failure> {
    let world = node.world.clone();
    fastctx_platform::task::blocking(move || read_here(&world, &resident))
        .await
        .map_err(|error| Failure::new(format!("reading the archive: {error}")))
}

/// What of an archive's manifest a reading needs.
#[derive(Deserialize)]
struct Manifest {
    made_at: jiff::Timestamp,
    whole: bool,
    #[serde(default)]
    short: Vec<ArchiveShort>,
    files: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    kind: String,
}

/// Reads the archive of `resident`, sealed here: by the ledger, so one whose
/// conversation was deleted since is read as well.
fn read_here(world: &WorldDir, resident: &ResidentId) -> io::Result<ArchiveRead> {
    let seal = ledger::seals(world)?
        .into_iter()
        .find(|seal| &seal.resident == resident)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{resident} was not sealed here")))?;
    let mut read = ArchiveRead {
        resident: resident.clone(),
        event: seal.event.clone(),
        sealed_at: seal.at,
        made_at: None,
        whole: false,
        short: Vec::new(),
        found: false,
        events: Vec::new(),
        earlier: 0,
        later: 0,
    };
    let root = archive::of_login(world, &seal.login);
    let done = root.join(archive::name(&seal));
    let manifest: Manifest = match fastctx_platform::disk::read(done.join("manifest.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            read.short.push(ArchiveShort::Making);
            return Ok(read);
        }
        Err(error) => return Err(error),
    };
    read.made_at = Some(manifest.made_at);
    read.whole = manifest.whole;
    read.short = manifest.short;
    let (file, ids) = observe::evidence_of(world, &seal.event)?.unwrap_or_default();
    let kept: Vec<&Entry> = manifest.files.iter().filter(|entry| entry.kind == "record").collect();
    // The record the event was read in, as archived; else the session's own
    // record, the first of them.
    let chosen = file
        .as_deref()
        .map(|file| file.trim_start_matches("projects/"))
        .and_then(|file| kept.iter().find(|entry| entry.path == file))
        .or_else(|| kept.iter().find(|entry| !entry.path.contains("/subagents/")))
        .or(kept.first());
    let Some(chosen) = chosen else {
        if !read.short.contains(&ArchiveShort::NoSessions) {
            read.short.push(ArchiveShort::NoSessions);
        }
        return Ok(read);
    };
    let bytes = fastctx_platform::disk::read(done.join("projects").join(&chosen.path))?;
    let lines: Vec<&[u8]> = bytes.split(|&byte| byte == b'\n').filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        return Ok(read);
    }
    // Each turn begins where the user spoke; what comes before the first is
    // a turn of its own.
    let mut starts: Vec<usize> = lines.iter().enumerate().filter(|(_, line)| spoke(line)).map(|(at, _)| at).collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    let rel = format!("projects/{}", chosen.path);
    let trigger = lines.iter().position(|line| evidence(&rel, line, &ids));
    read.found = trigger.is_some();
    let at = trigger.unwrap_or(lines.len() - 1);
    let turn = starts.iter().rposition(|start| *start <= at).unwrap_or(0);
    let mut first = turn.saturating_sub(BEFORE);
    let last = (turn + AFTER).min(starts.len() - 1);
    let end_of = |turn: usize| starts.get(turn + 1).copied().unwrap_or(lines.len());
    let size = |first: usize| lines[starts[first]..end_of(last)].iter().map(|line| line.len() + 1).sum::<usize>();
    while first < turn && size(first) > READ_AT_MOST {
        first += 1;
    }
    read.earlier = first as u32;
    read.later = (starts.len() - 1 - last) as u32;
    let mut shown = Vec::new();
    for line in &lines[starts[first]..end_of(last)] {
        match serde_json::from_slice::<Value>(line) {
            Ok(mut value) => {
                unattached(&mut value);
                serde_json::to_writer(&mut shown, &value).map_err(io::Error::other)?;
            }
            // A line that does not read is kept as it is: the reader says so.
            Err(_) => shown.extend_from_slice(line),
        }
        shown.push(b'\n');
    }
    // The reader of Claude Code's records reads a file: one of its own,
    // beside the archive, there no longer than the reading.
    static READING: AtomicU64 = AtomicU64::new(0);
    let reading =
        root.join(format!(".reading-{}-{}.jsonl", std::process::id(), READING.fetch_add(1, Ordering::Relaxed)));
    fastctx_platform::publish(&reading, &shown, fastctx_platform::Permissions::Private)?;
    let mut events = Vec::new();
    let parsed = fastctx_hosts::claude::transcript::read_history(&reading, &[], &HashSet::new(), &mut |event| {
        events.push(event);
        Ok(())
    });
    let removed = fastctx_platform::disk::remove_file(&reading);
    parsed?;
    removed?;
    read.events = events;
    Ok(read)
}

/// Whether the record `line` of the file `rel` is one of `records`: by its
/// own id, or, for a record that has none, as that line of that file.
fn evidence(rel: &str, line: &[u8], records: &[String]) -> bool {
    let Ok(text) = std::str::from_utf8(line) else { return false };
    let own = || serde_json::from_str::<Value>(text).ok()?.get("uuid")?.as_str().map(str::to_string);
    records.iter().any(|record| {
        if record.starts_with("line-") {
            observe::line_id(rel, text) == *record
        } else {
            text.contains(record.as_str()) && own().as_deref() == Some(record.as_str())
        }
    })
}

/// Whether the record `line` is the user speaking: neither a note of Claude
/// Code's nor what a tool answered, nor a summary of a compacted context.
fn spoke(line: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(line) else { return false };
    if value.get("type").and_then(Value::as_str) != Some("user")
        || value.get("isMeta").and_then(Value::as_bool) == Some(true)
        || value.get("isCompactSummary").and_then(Value::as_bool) == Some(true)
    {
        return false;
    }
    match value.get("message").and_then(|message| message.get("content")) {
        Some(Value::String(_)) => true,
        Some(Value::Array(blocks)) => {
            blocks.iter().any(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                && !blocks.iter().any(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
        }
        _ => false,
    }
}

/// Puts a placeholder where anything attached is: an image or a document,
/// wherever in the record it is.
fn unattached(value: &mut Value) {
    match value {
        Value::Object(object) => {
            if matches!(object.get("type").and_then(Value::as_str), Some("image" | "document")) {
                *value = serde_json::json!({ "type": "text", "text": PLACEHOLDER });
                return;
            }
            for inner in object.values_mut() {
                unattached(inner);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(unattached),
        _ => {}
    }
}
