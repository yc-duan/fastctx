//! Two readings of a Claude Code record that must agree: the context read
//! from the last compaction on (`transcript::read_context`) and the
//! context of the whole record (`transcript::read_with_cuts`). For each
//! record under some folders, one JSON line: whether every row of the
//! context, its order, projections, tail and parent agree, and whether
//! what the shorter reading could not make out is among what the whole
//! one could not; with how long each took.
//!
//! Usage:
//!   transcript_agree agree ROOT...
//!   transcript_agree measure context|whole FILE
//!       one reading of FILE: how long it took, the most memory the
//!       process held and how much it read (Linux)
//!   transcript_agree shake SEED ROUNDS WORK FILE...
//!       records cut at random bytes, added to while read, rewritten while
//!       read — cut short and written again, cut to nothing and put back as
//!       it was, overwritten in place by as many bytes, another file put in
//!       its place — each copy in WORK: the readings agree, or one fails as
//!       interrupted where the record was changed under it
//!   transcript_agree fuzz SEED COUNT WORK [again]
//!       made-up records of many compactions whose rows refer back in all
//!       the ways a context reading follows, each UUID once (or, with
//!       `again`, now and then written again): the readings agree

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fastctx_hosts::claude::transcript::{self, Transcript};
use serde_json::{Value, json};

fn records(root: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "subagents") {
                records(&path, found);
            }
        } else if path.extension().is_some_and(|extension| extension == "jsonl") {
            found.push(path);
        }
    }
}

/// Where two readings' contexts differ, by field; none where they agree.
fn differs(whole: &Transcript, latest: &Transcript) -> Vec<&'static str> {
    let mut differ = Vec::new();
    let mut field = |name, same: bool| {
        if !same {
            differ.push(name)
        }
    };
    field("context_uuids", whole.context_uuids == latest.context_uuids);
    field("context_times", whole.context_times == latest.context_times);
    field("context_messages", whole.context_messages == latest.context_messages);
    field("context_parent", whole.context_parent == latest.context_parent);
    field("context_tail", whole.context_tail == latest.context_tail);
    field("synthetic_tail", whole.synthetic_tail == latest.synthetic_tail);
    field("pending_cuts", whole.pending_cuts == latest.pending_cuts);
    field("retained_tail", whole.retained_tail == latest.retained_tail);
    differ
}

/// What the reading from the last compaction could not make out that the
/// whole one did not tell either.
fn problems_beyond(whole: &Transcript, latest: &Transcript) -> Vec<String> {
    if whole.problems_omitted > 0 {
        return Vec::new();
    }
    latest.problems.iter().filter(|problem| !whole.problems.contains(problem)).cloned().collect()
}

fn figure(file: &str, key: &str) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/self/{file}")).ok()?;
    let line = text.lines().find(|line| line.starts_with(key))?;
    line[key.len()..].split_whitespace().next()?.parse().ok()
}

/// How the context readings so far read, by `claude.context_read.<how>`.
fn read_how() -> std::collections::BTreeMap<String, u64> {
    fastctx_platform::readings::snapshot()
        .counts
        .into_iter()
        .filter_map(|count| count.name.strip_prefix("claude.context_read.").map(|how| (how.to_string(), count.value)))
        .collect()
}

fn agree(roots: &[String]) {
    let mut found = Vec::new();
    for root in roots {
        records(Path::new(root), &mut found);
    }
    found.sort();
    for path in found {
        let size = std::fs::metadata(&path).map(|metadata| metadata.len()).unwrap_or(0);
        let began = Instant::now();
        let whole = transcript::read_with_cuts(&path, &[]);
        let whole_ms = began.elapsed().as_millis() as u64;
        let (read_before, began, how_before) = (figure("io", "rchar:"), Instant::now(), read_how());
        let latest = transcript::read_context(&path, &[]);
        let latest_ms = began.elapsed().as_millis() as u64;
        let how: Vec<String> = read_how()
            .into_iter()
            .filter(|(how, count)| how_before.get(how) != Some(count))
            .map(|(how, _)| how)
            .collect();
        let read_bytes = figure("io", "rchar:").zip(read_before).map(|(after, before)| after - before);
        let line = match (&whole, &latest) {
            (Ok(whole), Ok(latest)) => json!({
                "path": path, "size": size, "whole_ms": whole_ms, "latest_ms": latest_ms, "latest_read": read_bytes,
                "context": whole.context_uuids.len(), "differs": differs(whole, latest), "how": how,
                "problems_whole": whole.problems.len(), "problems_latest": latest.problems.len(),
                "problems_beyond": problems_beyond(whole, latest),
            }),
            _ => json!({
                "path": path, "size": size,
                "whole": whole.as_ref().err().map(ToString::to_string),
                "latest": latest.as_ref().err().map(ToString::to_string),
            }),
        };
        println!("{line}");
    }
}

fn measure(reading: &str, path: &Path) {
    let (read_before, began) = (figure("io", "rchar:"), Instant::now());
    let result = match reading {
        "context" => transcript::read_context(path, &[]),
        "whole" => transcript::read_with_cuts(path, &[]),
        other => panic!("no reading {other}"),
    };
    let line = json!({
        "path": path, "reading": reading, "ms": began.elapsed().as_millis() as u64,
        "peak_kib": figure("status", "VmHWM:"),
        "read_bytes": figure("io", "rchar:").zip(read_before).map(|(after, before)| after - before),
        "ok": result.as_ref().map(|read| read.context_uuids.len()).map_err(ToString::to_string),
    });
    println!("{line}");
}

/// A small generator of choices, the same for the same seed.
struct Choices(u64);

impl Choices {
    fn below(&mut self, bound: u64) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % bound.max(1)
    }
}

/// The starts of the lines of `bytes`, and its end.
fn line_ends(bytes: &[u8]) -> Vec<usize> {
    let mut ends: Vec<usize> =
        bytes.iter().enumerate().filter(|(_, byte)| **byte == b'\n').map(|(at, _)| at + 1).collect();
    if ends.last() != Some(&bytes.len()) {
        ends.push(bytes.len());
    }
    ends
}

/// Both readings of `path`, as `agree` compares them: none where both fail
/// alike. A description of what differs.
fn compare(path: &Path) -> Option<String> {
    match (transcript::read_with_cuts(path, &[]), transcript::read_context(path, &[])) {
        (Ok(whole), Ok(latest)) => {
            let differ = differs(&whole, &latest);
            let beyond = problems_beyond(&whole, &latest);
            (!differ.is_empty() || !beyond.is_empty()).then(|| format!("differ {differ:?}, problems beyond {beyond:?}"))
        }
        (Err(whole), Err(latest)) if whole.kind() == latest.kind() => None,
        (whole, latest) => Some(format!(
            "whole {:?}, latest {:?}",
            whole.map(|_| ()).map_err(|error| error.to_string()),
            latest.map(|_| ()).map_err(|error| error.to_string())
        )),
    }
}

/// Whether `read` tells the context of `bytes` whole, or of `bytes` cut
/// where a reading would have taken just the record ids `read` holds: each
/// row's own and the sources of the messages queued while a turn ran
/// (`Transcript::uuids`), gathered line by line until they are the same.
fn told_by_prefix(bytes: &[u8], read: &Transcript, work: &Path) -> bool {
    let prefix = work.join("prefix.jsonl");
    let agrees = |cut: &[u8]| {
        std::fs::write(&prefix, cut).expect("a prefix");
        transcript::read_with_cuts(&prefix, &[]).is_ok_and(|whole| differs(&whole, read).is_empty())
    };
    if agrees(bytes) {
        return true;
    }
    let mut gathered: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut at = 0;
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        at += line.len();
        let Ok(row) = serde_json::from_slice::<Value>(line) else { continue };
        let own = row["isSidechain"] != true && row.get("agentId").is_none_or(Value::is_null);
        let progress = row["type"] == "progress"
            && matches!(row.pointer("/data/type").and_then(Value::as_str), Some("agent_progress" | "skill_progress"));
        if !own || progress {
            continue;
        }
        if let Some(uuid) = row.get("uuid").and_then(Value::as_str) {
            gathered.insert(uuid.to_string());
        }
        if row["type"] == "attachment"
            && row.pointer("/attachment/type").and_then(Value::as_str) == Some("queued_command")
            && let Some(source) = row.pointer("/attachment/source_uuid").and_then(Value::as_str)
        {
            gathered.insert(source.to_string());
        }
        if gathered.len() > read.uuids.len() {
            return false;
        }
        if gathered.len() == read.uuids.len() && gathered == read.uuids && agrees(&bytes[..at]) {
            return true;
        }
    }
    false
}

/// One record cut to nothing and written back whole while it is read whole,
/// and which prefix of it, if any, the reading tells: for finding out what
/// a reading that agrees with neither the record before nor after read.
fn restore_once(file: &Path, work: &Path, pause: u64) {
    std::fs::create_dir_all(work).expect("a work folder");
    let original = std::fs::read(file).expect("a record");
    let copy = work.join("restored.jsonl");
    std::fs::write(&copy, &original).expect("a copy");
    let writer = {
        let (copy, original) = (copy.clone(), original.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_micros(pause));
            let mut file = std::fs::OpenOptions::new().write(true).truncate(true).open(&copy).expect("cut");
            file.write_all(&original).expect("put back");
        })
    };
    let before = std::fs::metadata(&copy).map(|metadata| metadata.len()).unwrap_or(0);
    let read = transcript::read_with_cuts(&copy, &[]);
    let after = std::fs::metadata(&copy).map(|metadata| metadata.len()).unwrap_or(0);
    writer.join().expect("the writer");
    let read = match read {
        Ok(read) => read,
        Err(error) => return println!("{}", json!({"before": before, "after": after, "error": error.to_string()})),
    };
    let prefix = work.join("prefix.jsonl");
    let mut told = Vec::new();
    let mut at = 0usize;
    for line in original.split_inclusive(|byte| *byte == b'\n') {
        at += line.len();
        if (at as u64) < before.saturating_sub(4 << 20) && told.is_empty() && at < original.len() {
            continue;
        }
        std::fs::write(&prefix, &original[..at]).expect("a prefix");
        if transcript::read_with_cuts(&prefix, &[]).is_ok_and(|whole| differs(&whole, &read).is_empty()) {
            told.push(at);
            if told.len() >= 3 {
                break;
            }
        }
    }
    println!(
        "{}",
        json!({
            "size": original.len(), "before": before, "after": after,
            "context": read.context_uuids.len(), "uuids": read.uuids.len(), "tail": read.tail_uuid,
            "prefixes_that_agree": told,
        })
    );
}

fn shake(seed: u64, rounds: usize, work: &Path, files: &[String]) {
    std::fs::create_dir_all(work).expect("a work folder");
    let mut choices = Choices(seed | 1);
    let (mut looked, mut failed) = (0usize, 0usize);
    for file in files {
        let original = std::fs::read(file).expect("a record");
        let ends = line_ends(&original);
        let copy = work.join(Path::new(file).file_name().expect("a file name"));
        for round in 0..rounds {
            // Cut at a random byte: what a reader finds while a line is
            // being written.
            let cut = choices.below(original.len() as u64 + 1) as usize;
            std::fs::write(&copy, &original[..cut]).expect("a copy");
            if let Some(why) = compare(&copy) {
                failed += 1;
                println!("{}", json!({"file": file, "round": round, "shake": "cut", "at": cut, "why": why}));
            }
            looked += 1;
            // Added to while read: lines of the record itself written past
            // a cut at a line's end, one at a time. The context read is the
            // whole context of a prefix ending between where the file was
            // as the reading began and where it was once it ended.
            let start = ends[choices.below(ends.len() as u64) as usize];
            let more = (start + 64 * 1024).min(original.len());
            let stop = ends.iter().copied().find(|end| *end >= more).unwrap_or(original.len());
            std::fs::write(&copy, &original[..start]).expect("a copy");
            let writer = {
                let (copy, added) = (copy.clone(), original[start..stop].to_vec());
                std::thread::spawn(move || {
                    let mut file = std::fs::OpenOptions::new().append(true).open(&copy).expect("a copy to add to");
                    for line in added.split_inclusive(|byte| *byte == b'\n') {
                        file.write_all(line).expect("written");
                        std::thread::sleep(Duration::from_micros(200));
                    }
                })
            };
            let before = std::fs::metadata(&copy).map(|metadata| metadata.len()).unwrap_or(0) as usize;
            let latest = transcript::read_context(&copy, &[]);
            let after = std::fs::metadata(&copy).map(|metadata| metadata.len()).unwrap_or(0) as usize;
            writer.join().expect("the writer");
            looked += 1;
            match latest {
                Ok(latest) => {
                    // Some prefix from `before` to `after` reads as it did.
                    let prefix = work.join("prefix.jsonl");
                    let agreed =
                        ends.iter().copied().filter(|end| *end >= before.max(start) && *end <= after).any(|end| {
                            std::fs::write(&prefix, &original[..end]).expect("a prefix");
                            transcript::read_with_cuts(&prefix, &[])
                                .is_ok_and(|whole| differs(&whole, &latest).is_empty())
                        });
                    if !agreed {
                        failed += 1;
                        println!(
                            "{}",
                            json!({"file": file, "round": round, "shake": "added", "from": start, "before": before, "after": after})
                        );
                    }
                }
                Err(error) => {
                    failed += 1;
                    println!("{}", json!({"file": file, "round": round, "shake": "added", "error": error.to_string()}));
                }
            }
            // Changed while read, four ways: the reading tells the context of
            // the record before or after, or fails as interrupted.
            for way in ["shorter", "restored", "overwritten", "replaced"] {
                let cut = ends[choices.below(ends.len() as u64) as usize];
                std::fs::write(&copy, &original).expect("a copy");
                // What the record is once changed, and how it is changed.
                let after: Vec<u8> = match way {
                    "shorter" => original[..cut].to_vec(),
                    "overwritten" => {
                        // As many bytes as were there, taken from elsewhere in it.
                        let mut changed = original.clone();
                        let length = (1 + choices.below(4096) as usize).min(changed.len());
                        let at = choices.below((changed.len() - length) as u64 + 1) as usize;
                        let from = choices.below((original.len() - length) as u64 + 1) as usize;
                        changed[at..at + length].copy_from_slice(&original[from..from + length]);
                        changed
                    }
                    "replaced" => original[..cut].to_vec(),
                    _ => original.clone(),
                };
                // The bytes that differ, where they begin: all an overwrite writes.
                let first = original.iter().zip(&after).position(|(one, other)| one != other).unwrap_or(after.len());
                let last = original.iter().zip(&after).rposition(|(one, other)| one != other).unwrap_or(0);
                let differing = if first <= last { after[first..=last].to_vec() } else { Vec::new() };
                let writer = {
                    let (copy, after, pause, gap) =
                        (copy.clone(), after.clone(), choices.below(3_000), choices.below(2_000));
                    let way = way.to_string();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_micros(pause));
                        match way.as_str() {
                            "replaced" => {
                                let other = copy.with_extension("other");
                                std::fs::write(&other, &after).expect("another file");
                                std::fs::rename(&other, &copy).expect("put in its place");
                            }
                            "restored" => {
                                let mut file =
                                    std::fs::OpenOptions::new().write(true).truncate(true).open(&copy).expect("cut");
                                std::thread::sleep(Duration::from_micros(gap));
                                file.write_all(&after).expect("put back");
                            }
                            "overwritten" => {
                                use std::io::{Seek, SeekFrom};
                                let mut file =
                                    std::fs::OpenOptions::new().write(true).open(&copy).expect("overwritten");
                                if !differing.is_empty() {
                                    file.seek(SeekFrom::Start(first as u64)).expect("seek");
                                    file.write_all(&differing).expect("written");
                                }
                            }
                            _ => {
                                let mut file = std::fs::OpenOptions::new()
                                    .write(true)
                                    .truncate(true)
                                    .open(&copy)
                                    .expect("rewritten");
                                file.write_all(&after).expect("written");
                            }
                        }
                    })
                };
                let latest = transcript::read_context(&copy, &[]);
                let whole_now = transcript::read_with_cuts(&copy, &[]);
                writer.join().expect("the writer");
                looked += 1;
                // A reading that began while the record was being written
                // again took it as far as it had reached: what it tells is
                // that of a version cut after the last row it holds.
                let agrees =
                    |read: &Transcript| [&original, &after].into_iter().any(|bytes| told_by_prefix(bytes, read, work));
                for (reading, result) in [("latest", latest), ("whole", whole_now)] {
                    match result {
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                        // A record changed into one that cannot be read is
                        // told as the whole record's reading tells it.
                        Err(_) => {}
                        Ok(read) if agrees(&read) => {}
                        Ok(_) => {
                            failed += 1;
                            println!(
                                "{}",
                                json!({"file": file, "round": round, "shake": way, "reading": reading, "at": cut})
                            );
                        }
                    }
                }
            }
        }
    }
    println!("{}", json!({"looked": looked, "failed": failed}));
}

/// A made-up record: rows of a session that calls tools, compacts now and
/// then, and refers back as Claude Code's rows do — parents, the messages
/// or the segment a compaction keeps, the calls results answer, the rows
/// results name as their calls', retractions — with now and then a
/// reference to a row far back, or to none at all, an agent's row, a row
/// of bookkeeping and a row without a time. `again`: now and then a row
/// written again under the UUID of an earlier one.
fn made_up(choices: &mut Choices, again: bool) -> Vec<u8> {
    let rows = 40 + choices.below(400) as usize;
    let (mut lines, mut uuids, mut messages, mut calls) =
        (Vec::new(), Vec::<String>::new(), Vec::<String>::new(), Vec::<(String, String)>::new());
    let mut parent: Option<String> = None;
    let mut second = 0u64;
    for index in 0..rows {
        let uuid = if again && !uuids.is_empty() && choices.below(25) == 0 {
            uuids[choices.below(uuids.len() as u64) as usize].clone()
        } else {
            format!("r{index}")
        };
        second += 1 + choices.below(3);
        let at = if choices.below(60) == 0 {
            json!("never")
        } else {
            json!(format!("2026-12-01T{:02}:{:02}:{:02}.000Z", second / 3600 % 24, second / 60 % 60, second % 60))
        };
        // Now and then a reference to a row long before, or to none.
        let earlier = |choices: &mut Choices, among: &[String]| -> String {
            match choices.below(10) {
                0 => format!("nowhere{}", choices.below(5)),
                1 if !among.is_empty() => among[choices.below(among.len() as u64) as usize].clone(),
                _ if !among.is_empty() => {
                    among[among.len() - 1 - choices.below(among.len().min(4) as u64) as usize].clone()
                }
                _ => format!("nowhere{}", choices.below(5)),
            }
        };
        let mut row = match choices.below(20) {
            0..=3 => json!({"type": "user", "message": {"role": "user", "content": format!("words {index}")}}),
            4..=6 => {
                let id = format!("toolu_{index}");
                calls.push((id.clone(), uuid.clone()));
                json!({"type": "assistant", "message": {"id": format!("m{index}"), "role": "assistant", "model": "x", "content": [{"type": "text", "text": "calling"}, {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "ls"}}]}})
            }
            7..=9 if !calls.is_empty() => {
                let (id, source) = match choices.below(12) {
                    0 => (format!("toolu_none{}", choices.below(3)), None),
                    1 => {
                        let (id, source) = calls[choices.below(calls.len() as u64) as usize].clone();
                        (id, Some(source))
                    }
                    _ => {
                        let (id, source) = calls[calls.len() - 1].clone();
                        (id, Some(source))
                    }
                };
                let mut row = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "out"}]}});
                match (choices.below(5), source) {
                    (0, _) => row["sourceToolAssistantUUID"] = json!(earlier(choices, &uuids)),
                    (1, _) | (_, None) => {}
                    (_, Some(source)) => row["sourceToolAssistantUUID"] = json!(source),
                }
                row
            }
            10 | 11 => {
                json!({"type": "assistant", "message": {"id": format!("m{index}"), "role": "assistant", "model": "x", "content": [{"type": "text", "text": format!("answer {index}")}]}})
            }
            12 => {
                let mut row = json!({"type": "assistant", "message": {"id": format!("m{index}"), "role": "assistant", "model": "x", "content": [{"type": "text", "text": "again"}]}});
                row["supersedesUuids"] = json!([earlier(choices, &messages)]);
                row
            }
            13 => {
                json!({"type": "system", "subtype": "model_refusal_fallback", "retractedMessageUuids": [earlier(choices, &messages)]})
            }
            14 => {
                json!({"type": "attachment", "attachment": {"type": "queued_command", "source_uuid": earlier(choices, &uuids)}})
            }
            15 => json!({"type": "progress", "data": {"type": "bash_progress"}}),
            16 => {
                json!({"type": "user", "isSidechain": true, "agentId": "a1", "message": {"role": "user", "content": "an agent's"}})
            }
            17 => json!({"type": "file-history-snapshot", "snapshot": {}}),
            _ if messages.len() >= 2 => {
                // A compaction, its summary after it.
                let summary = format!("s{index}");
                let kept: Vec<String> =
                    messages.iter().rev().take(1 + choices.below(4) as usize).rev().cloned().collect();
                let metadata = match choices.below(8) {
                    0 => {
                        json!({"preservedSegment": {"anchorUuid": summary, "headUuid": kept[0], "tailUuid": kept[kept.len() - 1]}})
                    }
                    1 => json!({}),
                    2 => {
                        json!({"preservedMessages": {"anchorUuid": summary, "uuids": [earlier(choices, &messages), kept[kept.len() - 1]]}})
                    }
                    _ => json!({"preservedMessages": {"anchorUuid": summary, "uuids": kept}}),
                };
                let boundary = json!({"type": "system", "subtype": "compact_boundary", "uuid": uuid, "parentUuid": null, "logicalParentUuid": parent, "timestamp": at, "compactMetadata": metadata});
                lines.push(boundary);
                uuids.push(uuid.clone());
                parent = Some(uuid.clone());
                second += 1;
                let at = json!(format!(
                    "2026-12-01T{:02}:{:02}:{:02}.000Z",
                    second / 3600 % 24,
                    second / 60 % 60,
                    second % 60
                ));
                lines.push(json!({"type": "user", "isCompactSummary": true, "uuid": summary, "parentUuid": parent, "timestamp": at, "message": {"role": "user", "content": "summary"}}));
                uuids.push(summary.clone());
                parent = Some(summary);
                continue;
            }
            _ => json!({"type": "user", "message": {"role": "user", "content": format!("words {index}")}}),
        };
        if row["type"] != "progress" && row["type"] != "file-history-snapshot" {
            row["uuid"] = json!(uuid);
            row["parentUuid"] = json!(parent);
            if row["isSidechain"] != true {
                parent = Some(uuid.clone());
                if matches!(row["type"].as_str(), Some("user" | "assistant")) {
                    messages.push(uuid.clone());
                }
            }
            uuids.push(uuid);
        }
        row["timestamp"] = at;
        lines.push(row);
    }
    let mut bytes = Vec::new();
    for line in lines {
        let mut written = serde_json::to_vec(&line).expect("serializes");
        // Now and then a row's own id written escaped, as JSON allows:
        // looked for by its bytes, it is not found.
        if let Some(uuid) = line.get("uuid").and_then(Value::as_str)
            && choices.below(40) == 0
        {
            let plain = format!("\"uuid\":\"{uuid}\"");
            let escaped =
                format!("\"uuid\":\"{}\"", uuid.chars().map(|c| format!("\\u{:04x}", c as u32)).collect::<String>());
            let text = String::from_utf8(written).expect("UTF-8").replacen(&plain, &escaped, 1);
            written = text.into_bytes();
        }
        bytes.extend(written);
        bytes.push(b'\n');
    }
    bytes
}

fn fuzz(seed: u64, count: usize, work: &Path, again: bool) {
    std::fs::create_dir_all(work).expect("a work folder");
    let mut choices = Choices(seed | 1);
    let path = work.join("made-up.jsonl");
    let (mut failed, mut problems) = (0usize, 0usize);
    for round in 0..count {
        let record = made_up(&mut choices, again);
        std::fs::write(&path, &record).expect("a record");
        if let Ok(whole) = transcript::read_with_cuts(&path, &[]) {
            problems += usize::from(!whole.problems.is_empty());
        }
        if let Some(why) = compare(&path) {
            failed += 1;
            let kept = work.join(format!("differs-{seed}-{round}.jsonl"));
            std::fs::write(&kept, &record).expect("kept");
            println!("{}", json!({"round": round, "kept": kept, "why": why}));
        }
    }
    println!("{}", json!({"made_up": count, "failed": failed, "with_problems": problems, "again": again}));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("agree") => agree(&args[1..]),
        Some("measure") if args.len() == 3 => measure(&args[1], Path::new(&args[2])),
        Some("show") if args.len() == 2 => {
            let path = Path::new(&args[1]);
            for (name, read) in
                [("whole", transcript::read_with_cuts(path, &[])), ("latest", transcript::read_context(path, &[]))]
            {
                match read {
                    Ok(read) => println!(
                        "{name}: parent {:?} tail {:?} synthetic {} context {:?} problems {:?}",
                        read.context_parent, read.context_tail, read.synthetic_tail, read.context_uuids, read.problems
                    ),
                    Err(error) => println!("{name}: {error}"),
                }
            }
        }
        Some("restore-once") if args.len() == 4 => {
            restore_once(Path::new(&args[1]), Path::new(&args[2]), args[3].parse().expect("a pause"))
        }
        Some("fuzz") if args.len() >= 4 => fuzz(
            args[1].parse().expect("a seed"),
            args[2].parse().expect("a count"),
            Path::new(&args[3]),
            args.get(4).is_some_and(|again| again == "again"),
        ),
        Some("shake") if args.len() >= 5 => shake(
            args[1].parse().expect("a seed"),
            args[2].parse().expect("a number of rounds"),
            Path::new(&args[3]),
            &args[4..],
        ),
        _ => eprintln!("transcript_agree agree ROOT... | measure context|whole FILE | shake SEED ROUNDS WORK FILE..."),
    }
}
