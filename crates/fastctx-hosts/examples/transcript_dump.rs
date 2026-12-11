//! Prints what a whole reading of each Claude Code record under some
//! folders tells, one JSON line a record, so that two builds of the reader
//! can be compared line by line: the context whole, the problems, and
//! hashes of the events, record ids and agents. Built from two releases'
//! sources alike, it uses only what both offer.
//!
//! Usage:
//!   transcript_dump dump ROOT...              each record, whole
//!   transcript_dump measure history|agent FILE
//!       one reading of FILE: how long it took, the most memory the
//!       process held and how much it read (Linux)

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fastctx_hosts::claude::transcript::{self, Transcript};
use serde_json::{Value, json};
use xxhash_rust::xxh3::Xxh3;

fn records(root: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            records(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "jsonl") {
            found.push(path);
        }
    }
}

/// The agent a record beside a session is of: `subagents/agent-<id>.jsonl`.
fn agent_of(path: &Path) -> Option<String> {
    if path.parent()?.file_name()? != "subagents" {
        return None;
    }
    path.file_stem()?.to_str()?.strip_prefix("agent-").map(str::to_owned)
}

/// How many items, and the hash of them each as JSON.
fn hashed<T: serde::Serialize>(items: impl IntoIterator<Item = T>) -> String {
    let (mut hash, mut count) = (Xxh3::new(), 0);
    for item in items {
        hash.update(&serde_json::to_vec(&item).expect("serializes"));
        hash.update(b"\n");
        count += 1;
    }
    format!("{count}:{:016x}", hash.digest())
}

fn told(read: &Transcript) -> Value {
    let mut uuids: Vec<&String> = read.uuids.iter().collect();
    uuids.sort();
    let mut agents: Vec<&String> = read.agents().keys().collect();
    agents.sort();
    json!({
        "title": read.title,
        "pending_cuts": read.pending_cuts,
        "retained_tail": read.retained_tail,
        "tail_uuid": read.tail_uuid,
        "context_parent": read.context_parent,
        "context_tail": read.context_tail,
        "synthetic_tail": read.synthetic_tail,
        "context_uuids": hashed(&read.context_uuids),
        "context_times": hashed(&read.context_times),
        "context_messages": hashed(&read.context_messages),
        "context_last": read.context_uuids.iter().rev().take(3).collect::<Vec<_>>(),
        "problems": read.problems,
        "problems_omitted": read.problems_omitted,
        "refused": read.refused,
        "uuids": hashed(uuids),
        "events": hashed(&read.events),
        "agents": hashed(agents),
    })
}

fn read(path: &Path) -> std::io::Result<Transcript> {
    match agent_of(path) {
        Some(agent) => transcript::read_agent(path, &agent),
        None => transcript::read_continuing(path, &[], &HashSet::new()),
    }
}

/// A figure of this process from a file of `/proc/self` (Linux): the
/// number after `key`.
fn figure(file: &str, key: &str) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/self/{file}")).ok()?;
    let line = text.lines().find(|line| line.starts_with(key))?;
    line[key.len()..].split_whitespace().next()?.parse().ok()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("dump") => {
            let mut found = Vec::new();
            for root in &args[1..] {
                records(Path::new(root), &mut found);
            }
            found.sort();
            for path in found {
                let size = std::fs::metadata(&path).map(|metadata| metadata.len()).unwrap_or(0);
                let began = Instant::now();
                let line = match read(&path) {
                    Ok(read) => {
                        json!({"path": path, "size": size, "ms": began.elapsed().as_millis() as u64, "read": told(&read)})
                    }
                    Err(error) => json!({"path": path, "size": size, "error": error.to_string()}),
                };
                println!("{line}");
            }
        }
        Some("measure") if args.len() == 3 => {
            let path = Path::new(&args[2]);
            let (read_before, began) = (figure("io", "rchar:"), Instant::now());
            let result = match args[1].as_str() {
                "history" => transcript::read_continuing(path, &[], &HashSet::new()),
                "agent" => transcript::read_agent(path, &agent_of(path).expect("an agent's record")),
                other => panic!("no reading {other}"),
            };
            let ms = began.elapsed().as_millis() as u64;
            let line = json!({
                "path": path, "reading": args[1], "ms": ms,
                "peak_kib": figure("status", "VmHWM:"),
                "read_bytes": figure("io", "rchar:").zip(read_before).map(|(after, before)| after - before),
                "ok": result.as_ref().map(|read| read.events.len()).map_err(|error| error.to_string()),
            });
            println!("{line}");
        }
        _ => eprintln!("transcript_dump dump ROOT... | measure history|agent FILE"),
    }
}
