//! A short page needs no intermediate reservations. Keep the same durable
//! queue and letter identities, including a distinct final state frame.

use super::{BYTES, Emitted, Job, JobFacts, PARTS, QUEUE, Queue, STAGED, payloads};
use fastctx_storage::Error;
use std::io;

pub(super) fn publish(job: &Job, frames: &mut [JobFacts], emitted: &mut Emitted) -> io::Result<bool> {
    if frames.is_empty() || frames.len() > 2 {
        return Ok(false);
    }
    let after = emitted.sequence;
    let mut through = after;
    let mut length = 0;
    let mut data = Vec::with_capacity(frames.len());
    for frame in &mut *frames {
        through = through.checked_add(1).ok_or_else(|| io::Error::other("job facts sequence exhausted"))?;
        frame.sequence = through;
        let bytes = serde_json::to_vec(frame)?;
        length += bytes.len();
        if !payloads::Attached::fits(length) {
            return Ok(false);
        }
        let stored = payloads::Attached::one(bytes).map_err(io::Error::other)?;
        data.push((format!("{through:020}"), stored));
    }
    let owner = job.clone();
    let parts = job.family(PARTS);
    let state = job.family("facts-state");
    let legacy = job.family("facts-pending");
    let mut cursor = emitted.clone();
    cursor.sequence = through;
    let admission = 1024 + data.iter().map(|(_, d)| d.admission()).sum::<usize>();
    let installed = job.change(QUEUE, admission, move |rows, family| {
        if rows.exists(family, "value")? {
            return Err(Error::new("published fact frames still need delivery"));
        }
        // A timed-out legacy stage can have left reserved numbers and
        // unpublished pieces. Let the usual recovery path handle both.
        let pending = rows.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2)",
            (rows.conversation(), &parts),
            |row| row.get::<_, bool>(0),
        )?;
        if pending || !owner.advance(rows, after, through)? {
            return Ok(false);
        }
        for (key, stored) in data {
            let reference = stored.install(rows.connection(), rows.conversation())?;
            payloads::link(rows.connection(), rows.conversation(), &parts, &key, Some(reference))?;
            rows.put(&parts, &key, reference)?;
        }
        rows.put(&state, "value", &cursor)?;
        rows.delete(&legacy, "value")?;
        rows.put(family, "value", &Queue { next: after + 1, through })?;
        Ok(true)
    })?;
    if installed {
        emitted.sequence = through;
        BYTES.add(length as u64);
        STAGED.add(frames.len() as u64);
        fastctx_platform::readings::counter("node.facts.frames.together").add(frames.len() as u64);
    }
    Ok(installed)
}
