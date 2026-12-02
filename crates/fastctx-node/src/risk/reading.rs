//! A holder's reading of the archive of a conversation sealed on a machine
//! (`agent-pause-risk-control`): asked of that machine as the account the
//! holder chose, judged by its door and again here, before the archive is
//! read and again before it is answered, and read from the archive as it is
//! asked for: the turn the event that sealed the conversation was in, the
//! five before it and the one after, a turn being what follows each time the
//! user spoke as Claude Code's reader shows it (`transcript::spoke`), in the
//! record the event was read in and in no other, among its lines those of
//! the stream the event's own record is in: the session's own, or that of an
//! agent the session started, shown as a conversation of its own. What was
//! attached is shown as a placeholder. What is shown is taken in the same
//! reading that finds the record to hold, whole, what was copied, and is
//! answered within `ANSWER_AT_MOST`. Where the record is not in the archive,
//! holds none of the event's own records, or no longer holds what was
//! copied, nothing is shown, and the reading says why; an archive said to be
//! whole that does not hold what it says is made again. Nothing of it is kept
//! anywhere else: the copy the host's reader reads is in a directory emptied
//! as the node starts.

use super::{Seal, archive, hands, ledger, observe};
use crate::Node;
use crate::admission::Asker;
use fastctx_hosts::claude::transcript::{self, Transcript};
use fastctx_types::ResidentId;
use fastctx_types::access::{HubAccount, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::risk::{ArchiveRead, ArchiveShort};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many turns before the event's are shown, and after it.
const BEFORE: usize = 5;
const AFTER: usize = 1;
/// The most of the archived records one reading takes: past it, turns are
/// left out from the earliest, then the one after the event's, and then the
/// event's own turn is cut about the event's record.
const READ_AT_MOST: u64 = 8 << 20;
/// The most the events shown take as they are answered: past it, what is
/// read is narrowed as above, at most `NARROWED_AT_MOST` times.
const ANSWER_AT_MOST: u64 = 8 << 20;
const NARROWED_AT_MOST: usize = 8;
/// A line longer than this is neither read for where a turn begins nor for
/// the event: it is passed over.
const LINE_AT_MOST: usize = 64 << 20;
/// Why an archive is not whole is said of at most this many things.
const SHORT_AT_MOST: usize = 64;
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
        let read = here(node, resident).await?;
        // A holder no longer holding the machine once it is read is answered
        // nothing of it.
        hands::holds(node, &by, None)?;
        return Ok(read);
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
/// judged again here as `hands` judges a pausing, before it is read and
/// again before it is answered.
pub(crate) async fn answer(node: &Arc<Node>, asker: &Asker, resident: ResidentId) -> Result<RemoteReply, Failure> {
    let by = HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
    hands::holds(node, &by, Some(&asker.machine))?;
    let read = here(node, resident).await?;
    hands::holds(node, &by, Some(&asker.machine))?;
    Ok(RemoteReply::RiskArchive(Box::new(read)))
}

/// Empties the directory readings keep their copies in: at start, before
/// any reading, so a copy a reading stopped on a fault left is not kept.
pub(crate) fn clear_readings(world: &WorldDir, log: &crate::log::Log) {
    match fastctx_platform::disk::remove_dir_all(readings(world)) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => log.line(format_args!("emptying the archive readings' copies: {error}")),
    }
}

fn readings(world: &WorldDir) -> PathBuf {
    world.path().join("risk-archive").join(".reading")
}

/// Reads the archive of `resident`, sealed here, by its seal as this node
/// holds it, or as the ledger keeps it where its conversation was deleted
/// since; an archive found not to hold what it says is looked at again.
async fn here(node: &Arc<Node>, resident: ResidentId) -> Result<ArchiveRead, Failure> {
    let (world, seal, asked) = (node.world.clone(), node.risk.sealed(&resident), resident.clone());
    let mut read = fastctx_platform::task::blocking(move || read_here(&world, &asked, seal))
        .await
        .map_err(|error| Failure::new(format!("reading the archive: {error}")))?;
    // What this reading found goes before what its manifest kept, so an
    // answer cut to its length still says it; and an archive found altered is
    // made again however long the list.
    let altered = read.short.iter().any(|short| matches!(short, ArchiveShort::Altered { .. }));
    read.short.sort_by_key(|short| {
        !matches!(short, ArchiveShort::Making | ArchiveShort::NotHeld { .. } | ArchiveShort::Altered { .. })
    });
    read.short.truncate(SHORT_AT_MOST);
    if altered {
        let node = node.clone();
        fastctx_platform::task::spawn(async move { node.risk.look_again(&node, &resident).await });
    }
    Ok(read)
}

/// What a first reading of a record finds: where each line begins, where the
/// user spoke in each of its streams, the event's own record, and what the
/// record holds whole, to hold against its manifest.
struct Scanned {
    /// Where each line begins, and past the last, where the record ends.
    offsets: Vec<u64>,
    spoke: HashMap<Lane, Vec<usize>>,
    trigger: Option<Trigger>,
    bytes: u64,
    sha256: String,
}

/// Which stream of a record a line is in: the session's own, or that of an
/// agent the session started, by the agent's id where the line names it.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Lane {
    Own,
    Agent(Option<String>),
}

/// The event's own record: its line, when it was written, and its stream.
struct Trigger {
    line: usize,
    at: Option<jiff::Timestamp>,
    lane: Lane,
}

/// The event's own records, as a scan looks for them: by their own ids, and
/// as lines of the record where they have none.
struct Sought<'a> {
    ids: HashSet<&'a str>,
    lines: HashSet<&'a str>,
}

/// The lines a reading shows, from `from` to before `to`; how many turns
/// before and after them it leaves out; and whether the event's own turn is
/// shown in part.
struct Window {
    from: usize,
    to: usize,
    earlier: u32,
    later: u32,
    cut: bool,
}

/// Says `short` of `read` once.
fn say(read: &mut ArchiveRead, short: ArchiveShort) {
    if !read.short.contains(&short) {
        read.short.push(short);
    }
}

/// `read`, of a record of the archive that no longer holds what was copied:
/// nothing of it is shown, and the archive is not whole.
fn altered(mut read: ArchiveRead, path: &str) -> ArchiveRead {
    read.whole = false;
    say(&mut read, ArchiveShort::Altered { path: path.to_string() });
    read
}

/// Reads the archive of `resident`, sealed here as `seal` says, or the
/// ledger where it says nothing.
fn read_here(world: &WorldDir, resident: &ResidentId, seal: Option<Seal>) -> io::Result<ArchiveRead> {
    let held = seal.is_some();
    let seal = match seal {
        Some(seal) => seal,
        None => ledger::seal_of(world, resident)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{resident} was not sealed here")))?,
    };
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
        trigger_at: None,
        cut: false,
        unread: 0,
    };
    // Being made, or made again as it was found not to hold what it says:
    // nothing is shown until it is whole. Its conversation deleted as it
    // was being made, its seal held here no more, nothing says it was made:
    // made, it is read where it was.
    let done = archive::of_login(world, &seal.login).join(archive::name(&seal));
    if !seal.archived && (held || !fastctx_platform::disk::is_there(&done)) {
        read.short.push(ArchiveShort::Making);
        return Ok(read);
    }
    let listing = match archive::listing(&done, &seal) {
        Ok(Some(listing)) => listing,
        // One said to be made whole that holds no manifest is made again.
        Ok(None) => return Ok(altered(read, "manifest.json")),
        // A manifest that does not read, or is of something else, is not
        // what was made: made again.
        Err(error) if error.kind() == io::ErrorKind::InvalidData => return Ok(altered(read, "manifest.json")),
        Err(error) => return Err(error),
    };
    read.made_at = Some(listing.made_at);
    read.short = listing.short;
    read.short.truncate(SHORT_AT_MOST);
    read.whole = listing.whole;
    // The record the event was read in, and its own records in it.
    let Some((Some(file), ids)) = observe::evidence_of(world, &seal.event)? else {
        say(&mut read, ArchiveShort::NoEvidence { missing: 0, of: 0 });
        return Ok(read);
    };
    let Some(rel) = file.strip_prefix("projects/").map(str::to_string) else {
        say(&mut read, ArchiveShort::NotHeld { path: file });
        return Ok(read);
    };
    let Some(listed) = listing.records.iter().find(|record| record.path == rel) else {
        say(&mut read, ArchiveShort::NotHeld { path: rel });
        return Ok(read);
    };
    let path = done.join("projects").join(&listed.path);
    match fastctx_platform::disk::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => return Ok(altered(read, &listed.path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(altered(read, &listed.path)),
        Err(error) => return Err(error),
    }
    let sought = Sought {
        ids: ids.iter().filter(|id| !id.starts_with("line-")).map(String::as_str).collect(),
        lines: ids.iter().filter(|id| id.starts_with("line-")).map(String::as_str).collect(),
    };
    let mut scanned = match scan(&path, &file, &sought) {
        Ok(scanned) => scanned,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(altered(read, &listed.path)),
        Err(error) => return Err(error),
    };
    if scanned.bytes != listed.bytes || scanned.sha256 != listed.sha256 {
        return Ok(altered(read, &listed.path));
    }
    let Some(trigger) = scanned.trigger.take() else {
        let of = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        say(&mut read, ArchiveShort::NoEvidence { missing: of, of });
        return Ok(read);
    };
    let mut turns = scanned.spoke.remove(&trigger.lane).unwrap_or_default();
    // What comes before the first time the user spoke is a turn of its own.
    if turns.first() != Some(&0) {
        turns.insert(0, 0);
    }
    let offsets = &scanned.offsets;
    let widest = window(offsets, &turns, trigger.line, READ_AT_MOST, (0, offsets.len() - 1));
    if widest.from == widest.to {
        say(&mut read, ArchiveShort::Unread { path: listed.path.clone() });
        return Ok(read);
    }
    // What is shown is taken as the record is read whole once more, and so
    // is of a record that holds what was copied.
    let base = offsets[widest.from];
    let taken = match take(&path, base, offsets[widest.to], listed) {
        Ok(Some(taken)) => taken,
        Ok(None) => return Ok(altered(read, &listed.path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(altered(read, &listed.path)),
        Err(error) => return Err(error),
    };
    // Narrowed no further than the event's own record alone, and not read
    // again as it was.
    let alone = offsets[trigger.line + 1] - offsets[trigger.line];
    let (mut budget, mut tried) = (READ_AT_MOST, None);
    for _ in 0..NARROWED_AT_MOST {
        let mut chosen = window(offsets, &turns, trigger.line, budget, (widest.from, widest.to));
        // Narrowed less than what the lines it chose take, it chooses them
        // again: narrowed on, as far as the event's own record alone.
        while tried == Some((chosen.from, chosen.to)) && budget > alone {
            budget = (budget - budget / 4).max(alone);
            chosen = window(offsets, &turns, trigger.line, budget, (widest.from, widest.to));
        }
        if chosen.from == chosen.to || tried == Some((chosen.from, chosen.to)) {
            break;
        }
        tried = Some((chosen.from, chosen.to));
        let slice = &taken[to_index(offsets[chosen.from] - base)..to_index(offsets[chosen.to] - base)];
        let transcript = parse(world, &shown(slice, &trigger.lane)?)?;
        if transcript.events.is_empty() {
            break;
        }
        // The answer as a whole is held to what one reading answers.
        let answer = ArchiveRead {
            found: true,
            trigger_at: trigger.at,
            earlier: chosen.earlier,
            later: chosen.later,
            cut: widest.cut || chosen.cut || transcript.refused.is_some(),
            unread: u32::try_from(transcript.problems.len() + transcript.problems_omitted).unwrap_or(u32::MAX),
            events: transcript.events,
            ..read.clone()
        };
        let mut counted = Counted(0);
        serde_json::to_writer(&mut counted, &answer).map_err(io::Error::other)?;
        if counted.0 <= ANSWER_AT_MOST {
            return Ok(answer);
        }
        let narrower = u128::from(budget) * u128::from(ANSWER_AT_MOST) * 9 / (10 * u128::from(counted.0));
        budget = u64::try_from(narrower).unwrap_or(u64::MAX).min(budget - budget / 4).max(alone);
    }
    // Nothing of the event's turn could be shown within what one reading
    // answers.
    say(&mut read, ArchiveShort::Unread { path: listed.path.clone() });
    Ok(read)
}

fn to_index(at: u64) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

/// Counts what is written to it.
struct Counted(u64);

impl io::Write for Counted {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The lines shown, as `Window` says: the event's turn, the five before it
/// and the one after, within `budget` bytes and the lines `lo` to before
/// `hi`; past the budget, fewer before, then none after, then the event's
/// own turn cut about the event's record. A turn only partly within `lo` to
/// `hi` is shown as far as it is.
fn window(offsets: &[u64], turns: &[usize], trigger: usize, budget: u64, (lo, hi): (usize, usize)) -> Window {
    let lines = offsets.len() - 1;
    let span = |from: usize, to: usize| offsets[to] - offsets[from];
    let start = |turn: usize| turns[turn].clamp(lo, hi);
    let end = |turn: usize| turns.get(turn + 1).copied().unwrap_or(lines).clamp(lo, hi);
    let count = |turns: usize| u32::try_from(turns).unwrap_or(u32::MAX);
    let turn = turns.iter().rposition(|start| *start <= trigger).unwrap_or(0);
    let mut first = turn.saturating_sub(BEFORE);
    while first < turn && end(first) <= lo {
        first += 1;
    }
    let mut last = (turn + AFTER).min(turns.len() - 1);
    while last > turn && start(last) >= hi {
        last -= 1;
    }
    while first < turn && span(start(first), end(last)) > budget {
        first += 1;
    }
    if span(start(first), end(last)) > budget {
        last = turn;
    }
    let (earlier, later) = (count(first), count(turns.len() - 1 - last));
    if span(start(turn), end(turn)) <= budget {
        return Window { from: start(first), to: end(last), earlier, later, cut: false };
    }
    let (lo, hi) = (start(turn), end(turn));
    if trigger < lo || trigger >= hi || span(trigger, trigger + 1) > budget {
        return Window { from: trigger, to: trigger, earlier, later, cut: true };
    }
    let (mut from, mut to) = (trigger, trigger + 1);
    loop {
        let mut grew = false;
        if from > lo && span(from - 1, to) <= budget {
            from -= 1;
            grew = true;
        }
        if to < hi && span(from, to + 1) <= budget {
            to += 1;
            grew = true;
        }
        if !grew {
            return Window { from, to, earlier, later, cut: true };
        }
    }
}

/// Reads the record at `path` once: where each line begins, where the user
/// spoke in each stream, the event's own record as `sought`, and its size
/// and digest.
fn scan(path: &Path, file: &str, sought: &Sought) -> io::Result<Scanned> {
    let mut reader = io::BufReader::new(fastctx_platform::disk::open(path)?);
    let mut digest = Sha256::new();
    let (mut offsets, mut spoke, mut trigger) = (Vec::new(), HashMap::<Lane, Vec<usize>>::new(), None);
    let (mut at, mut line) = (0u64, Vec::new());
    loop {
        line.clear();
        let (read, whole) = bounded_line(&mut reader, &mut line, &mut digest)?;
        if read == 0 {
            break;
        }
        let index = offsets.len();
        offsets.push(at);
        at += read;
        if !whole {
            continue;
        }
        let text = trim_newline(&line);
        let Ok(mut value) = serde_json::from_slice::<Value>(text) else { continue };
        // Turns are counted on the line as it is shown, what was attached a
        // placeholder; words the user sent while a turn ran begin one too.
        unattached(&mut value);
        if transcript::spoke(&value) || queued(&value) {
            spoke.entry(lane_of(&value)).or_default().push(index);
        }
        if trigger.is_none() && evidence(file, text, &value, sought) {
            trigger = Some(Trigger {
                line: index,
                at: value.get("timestamp").and_then(Value::as_str).and_then(|at| at.parse().ok()),
                lane: lane_of(&value),
            });
        }
    }
    offsets.push(at);
    Ok(Scanned { offsets, spoke, trigger, bytes: at, sha256: format!("{:x}", digest.finalize()) })
}

/// Reads one line into `line`, up to `LINE_AT_MOST` of it, every byte of it
/// counted and digested: how many bytes it took, and whether it was read
/// whole.
fn bounded_line(reader: &mut impl BufRead, line: &mut Vec<u8>, digest: &mut Sha256) -> io::Result<(u64, bool)> {
    let (mut taken, mut whole) = (0u64, true);
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok((taken, whole));
        }
        let (used, ended) = match available.iter().position(|&byte| byte == b'\n') {
            Some(end) => (end + 1, true),
            None => (available.len(), false),
        };
        digest.update(&available[..used]);
        if whole && line.len() + used <= LINE_AT_MOST {
            line.extend_from_slice(&available[..used]);
        } else {
            whole = false;
            line.clear();
        }
        reader.consume(used);
        taken += used as u64;
        if ended {
            return Ok((taken, whole));
        }
    }
}

fn trim_newline(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n").unwrap_or(line)
}

/// Reads the record at `path` whole once more, keeping the bytes from `from`
/// to before `to`: none where it does not hold what `listed` says.
fn take(path: &Path, from: u64, to: u64, listed: &archive::Listed) -> io::Result<Option<Vec<u8>>> {
    let mut reader = io::BufReader::new(fastctx_platform::disk::open(path)?);
    let mut digest = Sha256::new();
    let mut kept = Vec::with_capacity(to_index(to - from));
    let mut at = 0u64;
    loop {
        let used = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                break;
            }
            digest.update(available);
            let length = available.len() as u64;
            let (start, end) = (from.max(at), to.min(at + length));
            if start < end {
                kept.extend_from_slice(&available[to_index(start - at)..to_index(end - at)]);
            }
            at += length;
            available.len()
        };
        reader.consume(used);
    }
    let holds = at == listed.bytes && format!("{:x}", digest.finalize()) == listed.sha256;
    Ok((holds && kept.len() as u64 == to - from).then_some(kept))
}

/// Whether the record `value` is the user's words taken in while a turn ran
/// (`queued_command`): where a turn begins, though no prompt of its own
/// follows.
fn queued(value: &Value) -> bool {
    value["type"] == "attachment" && value.pointer("/attachment/type").and_then(Value::as_str) == Some("queued_command")
}

/// The stream a line is in.
fn lane_of(value: &Value) -> Lane {
    let agent = value.get("agentId").and_then(Value::as_str);
    if value.get("isSidechain").and_then(Value::as_bool) == Some(true) || agent.is_some() {
        Lane::Agent(agent.map(str::to_string))
    } else {
        Lane::Own
    }
}

/// The lines of `raw` in the stream `lane`, each with what was attached
/// replaced by a placeholder; an agent's without what marks it as an
/// agent's, so it reads as a conversation of its own. A line that does not
/// read is kept as it is, and the host's reader says so.
fn shown(raw: &[u8], lane: &Lane) -> io::Result<Vec<u8>> {
    let mut shown = Vec::with_capacity(raw.len());
    for line in raw.split(|&byte| byte == b'\n').filter(|line| !line.is_empty()) {
        match serde_json::from_slice::<Value>(line) {
            Ok(mut value) => {
                if lane_of(&value) != *lane {
                    continue;
                }
                if let (Lane::Agent(_), Some(object)) = (lane, value.as_object_mut()) {
                    object.remove("isSidechain");
                    object.remove("agentId");
                }
                unattached(&mut value);
                serde_json::to_writer(&mut shown, &value).map_err(io::Error::other)?;
            }
            Err(_) => shown.extend_from_slice(line),
        }
        shown.push(b'\n');
    }
    Ok(shown)
}

/// What Claude Code's reader makes of `lines`: read from a file of its own,
/// in a directory emptied at start, there no longer than the reading.
fn parse(world: &WorldDir, lines: &[u8]) -> io::Result<Transcript> {
    static READING: AtomicU64 = AtomicU64::new(0);
    let directory = readings(world);
    fastctx_platform::disk::create_dir_all(&directory)?;
    let reading = directory.join(format!("{}-{}.jsonl", std::process::id(), READING.fetch_add(1, Ordering::Relaxed)));
    fastctx_platform::publish(&reading, lines, fastctx_platform::Permissions::Private)?;
    let mut events = Vec::new();
    let parsed = transcript::read_history(&reading, &[], &HashSet::new(), &mut |event| {
        events.push(event);
        Ok(())
    });
    let removed = fastctx_platform::disk::remove_file(&reading);
    let mut transcript = parsed?;
    removed?;
    transcript.events = events;
    Ok(transcript)
}

/// Whether the record `text` (read as `value`) of the file `file` is one of
/// the event's own: by its own id, or, for one sought as a line, as that
/// line of that file.
fn evidence(file: &str, text: &[u8], value: &Value, sought: &Sought) -> bool {
    if value.get("uuid").and_then(Value::as_str).is_some_and(|own| sought.ids.contains(own)) {
        return true;
    }
    if sought.lines.is_empty() {
        return false;
    }
    let Ok(text) = std::str::from_utf8(text) else { return false };
    sought.lines.contains(observe::line_id(file, text).as_str())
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
