//! Give the native CLI a retained prefix without editing the source transcript.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use fastctx_hosts::claude::{exchange, transcript};
use fastctx_types::ipc::Failure;
use serde_json::Value;

use crate::Node;

/// The temporary native JSONL is kept until the child persists its own history.
pub(super) fn prefix(
    node: &Node,
    session: &str,
    directory: &Path,
    point: &Value,
    checkpoints: &mut Option<Value>,
) -> Result<PathBuf, Failure> {
    let anchor =
        point["retained_until"].as_str().ok_or_else(|| Failure::new("the selected turn has no saved anchor"))?;
    let count = point["hashes"].as_array().ok_or_else(|| Failure::new("the selected turn has no saved prefix"))?.len();
    let original = exchange::transcript(&exchange::sessions(node.world.path()).join(session))
        .map_err(failure)?
        .ok_or_else(|| Failure::new("Claude did not identify its source history"))?;
    let input = fastctx_platform::disk::open(original).map_err(failure)?;
    let length = input.metadata().map_err(failure)?.len();
    let source = directory.join("claude-fork-source");
    fastctx_platform::ensure_private_dir(&source).map_err(failure)?;
    let path = source.join(format!("{session}.jsonl"));
    let mut output = fastctx_platform::disk::open_with(std::fs::OpenOptions::new().create_new(true).write(true), &path)
        .map_err(failure)?;
    let mut input = std::io::BufReader::new(input.take(length));
    let (mut row, mut offset, mut boundary, mut number) = (Vec::new(), 0_u64, None, 0);
    // A line past the bound World reads ends the fork here: the source is
    // not copied in part (design §28.49).
    while {
        number += 1;
        fastctx_hosts::bounded::read_line(&mut input, &mut row, number).map_err(failure)? != 0
    } {
        output.write_all(&row).map_err(failure)?;
        offset += row.len() as u64;
        if fastctx_hosts::bounded::too_many_values(&row) {
            let why = format!("holds more than {} values", fastctx_hosts::bounded::VALUES_MOST);
            return Err(failure(fastctx_hosts::bounded::refused(number, &why)));
        }
        if let Ok(value) = serde_json::from_slice::<Value>(&row)
            && value["uuid"] == anchor
            && value["isSidechain"] != true
        {
            boundary = Some(offset);
        }
        row.clear();
    }
    let boundary =
        boundary.ok_or_else(|| Failure::new("the selected anchor is no longer in Claude's saved history"))?;
    output.set_len(boundary).map_err(failure)?;
    output.sync_all().map_err(failure)?;
    drop(output);
    let mut read = transcript::read_context(&path, &[]).map_err(failure)?;
    // A source resumed from its file holds none of the messages that said
    // nothing there; its checkpoints name the ones it holds.
    if read.context_uuids.len() != count
        && let Some(held) = checkpoints.as_ref().and_then(|checkpoints| checkpoints["uuids"].as_array())
    {
        let held: HashSet<&str> = held.iter().filter_map(Value::as_str).collect();
        read.pass_over(|uuid| held.contains(uuid));
    }
    if !read.problems.is_empty()
        || read.context_uuids.len() != count
        || read.context_uuids.last().map(String::as_str) != Some(anchor)
    {
        return Err(Failure::new("the saved prefix does not match the selected turn; its native history changed"));
    }
    if let Some(checkpoints) = checkpoints {
        checkpoints["messages"] = point["hashes"].clone();
        checkpoints["uuids"] =
            serde_json::to_value(&read.context_uuids).map_err(|error| Failure::new(error.to_string()))?;
        checkpoints["last_uuid"] = anchor.into();
        checkpoints["last_raw_uuid"] =
            serde_json::to_value(read.context_tail).map_err(|error| Failure::new(error.to_string()))?;
        if let Some(turns) = checkpoints["turns"].as_object_mut() {
            turns.retain(|_, point| point["after"].as_u64().is_some_and(|after| after <= count as u64));
        }
    }
    Ok(path)
}

fn failure(error: std::io::Error) -> Failure {
    Failure::new(error.to_string())
}
