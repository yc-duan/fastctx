//! Receipt of an executor's fact frame. The final metadata, the work
//! needed to retrieve a closed log, and the business receipt are one WAL
//! commit. A transport acknowledgement can never get ahead of them.

use crate::{Node, job_assets::remote, letters::Stamp, records::Rows};
use fastctx_storage::{
    Result,
    rusqlite::{Connection, OptionalExtension},
};
use fastctx_types::{ResidentId, run::Capture, run_facts::JobFacts};
use std::io;
use tokio::sync::watch;

pub(super) struct Arrival {
    pub stamp: Stamp,
    pub bytes: usize,
    collection: Option<(ResidentId, remote::Sender, watch::Sender<()>)>,
}

impl Arrival {
    pub(super) fn new(
        node: &Node,
        id: &ResidentId,
        update: &JobFacts,
        sender: Option<remote::Sender>,
        stamp: Stamp,
    ) -> io::Result<Self> {
        let mut bytes = stamp.bytes();
        let managed = node.residents.about(id).is_some_and(|(about, _)| about.world_managed());
        let collection = if managed
            && let Some(sender) = sender.filter(|_| update.finished_at.is_some() || update.output.is_some())
        {
            bytes += fastctx_types::json_size(&(&sender, id, &update.call_id, &update.job))? + 1024;
            Some((id.clone(), sender, node.collect_output.clone()))
        } else {
            None
        };
        Ok(Self { stamp, bytes, collection })
    }

    pub(super) fn commit(self, db: &Connection, scope: &str, update: &JobFacts) -> Result<Option<watch::Sender<()>>> {
        let mut wake = None;
        if let Some((id, sender, notify)) = self.collection
            && let Some(capture) = capture(db, scope, id, update)?
            && remote::remember_in(&Rows::in_transaction(db, scope), sender, capture)?
        {
            wake = Some(notify);
        }
        self.stamp.record(db)?;
        Ok(wake)
    }
}

/// Either the terminal state or the output fingerprint may arrive first.
/// Read their combination and the executor's original start in this write.
fn capture(db: &Connection, scope: &str, resident: ResidentId, update: &JobFacts) -> Result<Option<Capture>> {
    let Some(saved) = super::sql::job(db, scope, update)? else { return Ok(None) };
    let Some(finished) = saved.finished_at else { return Ok(None) };
    let Some(output) = saved.output.and_then(|o| o.content) else { return Ok(None) };
    let started: Option<String> = db
        .prepare_cached(
            "SELECT started FROM run_job_sources WHERE conversation=?1 AND call=?2 AND machine=?3 AND job=?4",
        )?
        .query_row((scope, &update.call_id, update.machine.as_str(), update.job.as_str()), |row| row.get(0))
        .optional()?
        .flatten();
    let Some(started) = started.and_then(|at| at.parse().ok()) else { return Ok(None) };
    Ok(Some(Capture { resident, job: update.job.clone(), call: update.call_id.clone(), started, finished, output }))
}
