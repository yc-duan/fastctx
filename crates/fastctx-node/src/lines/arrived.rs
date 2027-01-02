//! An executor's local output moves inside its conversation. Its historic
//! path identifies the job but is never opened on the receiving device.

use crate::{Node, job_reader};
use fastctx_types::{JobId, lines::OutputArchive};
use std::{path::PathBuf, sync::Arc};

pub(super) struct Journal {
    pub output: PathBuf,
    pub record: PathBuf,
    pub notes: bool,
    _reading: job_reader::Lease,
}

pub(super) async fn find(node: &Arc<Node>, archive: &OutputArchive, job: &JobId, path: &str) -> Option<Journal> {
    if node.is_me(&archive.executor) || !crate::relocation::executor(node, &archive.owner, &archive.executor) {
        return None;
    }
    let (node, archive, job, requested) = (node.clone(), archive.clone(), job.clone(), path.to_owned());
    fastctx_platform::task::blocking(move || {
        let room = node.world.conversation(&archive.owner.resident);
        let record = room.job_record(&job);
        let reading = job_reader::hold(&node, &record)?;
        if !fastctx_platform::disk::symlink_metadata(&record).ok()?.is_file() {
            return None;
        }
        let facts = fastctx_hands::run::record::read(&record).ok()?;
        let owner = facts.owner.resident()?;
        let mut output = room.job_output(&job);
        let historical = std::path::Path::new(&facts.output);
        if facts.id != job
            || facts.machine != archive.executor
            || owner.resident != archive.owner.resident
            || !crate::relocation::here(&node, owner)
            || !crate::relocation::output(&node, owner, &job, &facts.machine, historical, &output)
            || facts.output_ended_at.is_none()
            || facts.end.is_none()
        {
            return None;
        }
        let notes = requested == facts.output;
        let expected = if notes {
            if facts.output_lost.is_some() {
                return None;
            }
            facts.output_drained.as_ref().map(|d| d.stdout)
        } else {
            if facts.stderr.as_deref() != Some(&requested)
                || facts.stderr_lost.is_some()
                || historical.with_extension("stderr.log") != std::path::Path::new(&requested)
            {
                return None;
            }
            output.set_extension("stderr.log");
            facts.output_drained.as_ref().map(|d| d.stderr)
        };
        let actual = fastctx_platform::disk::symlink_metadata(&output).ok()?;
        if !actual.is_file() || expected.is_some_and(|size| actual.len() != size) {
            return None;
        }
        Some(Journal { output, record, notes, _reading: reading })
    })
    .await
}
