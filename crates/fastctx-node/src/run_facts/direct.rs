//! The facts of a job whose owner lives on this machine go straight into the
//! owner's records, with none of the queue that carries them to another
//! machine: no frame is staged, linked and taken off a queue again.

use super::updates::Emitted;
use crate::{Node, job_metadata::Job};
use fastctx_types::{ResidentId, run_facts::JobFacts};
use std::{collections::HashSet, io, path::PathBuf, sync::LazyLock};

static RECEIVED: LazyLock<&'static fastctx_platform::readings::Counter> =
    LazyLock::new(|| fastctx_platform::readings::counter("node.facts.frames.here"));

/// Jobs begun before this node started whose unpublished frames were looked
/// for: an earlier program, or this one on the queue, may have left some.
static LOOKED: LazyLock<fastctx_platform::sync::Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

/// Delivers a page of facts of `job` to `owner`, a resident of this machine.
/// Each frame is numbered as one queued for another machine is, then
/// received, and the job's cursors are written once the whole page is in. A
/// stop anywhere between leaves the cursors where they were: the same facts
/// are made again from the job's journal under later numbers, and the
/// records take each of them once (`acceptance`).
pub(super) fn deliver(
    node: &Node,
    job: &Job,
    owner: &ResidentId,
    update: JobFacts,
    emitted: &mut Emitted,
) -> io::Result<()> {
    let frames = super::frames::split(update)?;
    if frames.len() > super::frame_queue::MAX_PARTS {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "one fact page exceeds its 4096-frame budget"));
    }
    for mut frame in frames {
        frame.sequence = job.next_sequence(emitted.sequence)?;
        emitted.sequence = frame.sequence;
        super::storage::receive(node, owner, &frame)?;
        RECEIVED.add(1);
        // A lab kill point: a frame received, the job's cursors not written.
        fastctx_platform::lab::die_at("facts-direct", "");
    }
    job.put("facts-state", emitted)
}

/// Clears, once in this node's life, frames staged for a job begun before
/// it and never published (`frame_queue::clear_unpublished`).
pub(super) fn clear_earlier(
    node: &Node,
    record_path: &std::path::Path,
    began: jiff::Timestamp,
    job: &Job,
) -> io::Result<()> {
    if began >= node.started {
        return Ok(());
    }
    if LOOKED.lock().contains(record_path) {
        return Ok(());
    }
    super::frame_queue::clear_unpublished(job)?;
    LOOKED.lock().insert(record_path.to_path_buf());
    Ok(())
}
