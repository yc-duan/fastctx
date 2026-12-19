//! Look up one execution for a log reader. Even older nodes that ignore
//! the optional location cannot substitute a different machine's job.
use crate::{Error, World};
use fastctx_types::{Call, JobId, Reply, access::Written, run::JobRecord, town::Looked};

impl World {
    pub async fn job(&self, id: &JobId, at: Option<&Written>) -> Result<(Written, Box<JobRecord>), Error> {
        let requested = if let Some(at) = at
            && let Some(hub) = &at.hub
        {
            let accounts = self.accounts().await?;
            let seen = accounts
                .hubs
                .iter()
                .find(|entry| &entry.name == hub)
                .ok_or_else(|| Error::Other(format!("unknown network {hub}")))?;
            Some((seen.hub.clone(), seen.me.as_ref().unwrap_or(&accounts.machine) == &at.name))
        } else {
            None
        };
        let Reply::Looked { looked } =
            self.call(Call::Look { ids: vec![id.to_string()], machine: at.cloned() }).await?.0
        else {
            return Err(Error::Unexpected("expected job details".into()));
        };
        let one = looked.into_iter().next().ok_or_else(|| Error::Other(format!("no details for {id}")))?;
        let mut jobs = one.found.into_iter().filter_map(|entry| {
            let machine = entry.written();
            let Looked::Job { record, source } = entry else { return None };
            if let Some((hub, local)) = &requested
                && !source.as_ref().map_or(*local, |value| &value.hub == hub)
            {
                return None;
            }
            if &record.id != id
                || at.is_some_and(|at| {
                    at.name != machine.name || at.hub.is_some() && machine.hub.is_some() && at.hub != machine.hub
                })
            {
                return None;
            }
            Some((at.cloned().unwrap_or(machine), record))
        });
        let Some(job) = jobs.next() else {
            let missing = one.unasked.len();
            return Err(Error::Other(if missing == 0 {
                format!("no accessible record for {id}")
            } else {
                format!("no accessible record for {id}; {missing} machines did not answer")
            }));
        };
        if jobs.next().is_some() {
            return Err(Error::Other(format!("{id} names multiple jobs; use JOB@MACHINE")));
        }
        Ok(job)
    }
}
