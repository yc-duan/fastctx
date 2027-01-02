//! A crash before the signed offer is visible leaves only scratch. After it
//! is visible, only a terminal decision by the named receiver opens the
//! source gate. Decline and install are mutually exclusive on the receiver.
use super::*;
use fastctx_platform::{Permissions, durable_file::sync_directory, publish_new};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Exported,
    Installing,
    Installed,
    Accepted,
    Declined,
    Retiring,
    Retired,
    Cancelled,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Job {
    pub offer: Signed,
    pub packet: PathBuf,
    pub phase: Phase,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    operation: String,
    offer: Digest,
    accepted: bool,
}

impl Job {
    pub fn ticket(&self) -> Result<Ticket> {
        let t: Ticket = self.offer.claim()?;
        ensure!(valid_operation(&t.operation), "invalid stored transfer");
        self.offer.verified(&t.source.key, Domain::LoginTransfer)?;
        Ok(t)
    }

    pub fn folder(&self, local: &Local) -> Result<PathBuf> {
        local.operation(&self.ticket()?.operation)
    }

    pub fn save(&self, local: &Local) -> Result<()> {
        let dir = self.folder(local)?;
        files::directory(&local.world.path().join(TRANSFERS))?;
        files::directory(&dir)?;
        files::write(&dir.join("job.json"), self)
    }

    pub fn load(local: &Local, id: &str) -> Result<Option<Self>> {
        let path = local.operation(id)?.join("job.json");
        let job: Option<Self> = files::optional(&path)?;
        if let Some(job) = &job {
            ensure!(job.ticket()?.operation == id, "transfer journal mismatch");
        }
        Ok(job)
    }

    pub fn acquire(&self, local: &Local) -> Result<()> {
        let id = self.ticket()?.operation;
        if let Some(active) = pending(local)? {
            ensure!(active == id, "finish the pending login transfer {active} first");
        } else {
            publish_new(&local.pending(), &serde_json::to_vec(self)?, Permissions::Private)?;
        }
        Ok(())
    }

    pub fn unlock(&self, local: &Local) -> Result<()> {
        if let Some(id) = pending(local)? {
            ensure!(id == self.ticket()?.operation, "another transfer holds the maintenance lock");
            files::discard(&local.pending())?;
        }
        Ok(())
    }

    pub fn decide(&mut self, local: &Local, accepted: bool) -> Result<()> {
        let ticket = self.ticket()?;
        let key = local.key()?;
        ensure!(ticket.target.key == key.public(), "not the appointed receiver");
        ensure!(
            if accepted {
                matches!(self.phase, Phase::Installed | Phase::Accepted)
            } else {
                self.phase == Phase::Declined
            },
            "the decision for this transfer cannot be changed"
        );
        let receipt = Signed::new(
            &key,
            Domain::LoginReceipt,
            &Receipt { operation: ticket.operation, offer: Digest(sha256(&self.offer.data.0)), accepted },
        );
        self.phase = if accepted { Phase::Accepted } else { Phase::Declined };
        self.save(local)?;
        let dir = self.folder(local)?;
        files::write(&dir.join("receipt.json"), &receipt)?;
        sync_directory(&dir)?;
        self.cleanup(&dir)
    }

    /// A receipt may survive a crash before its staging data is removed.
    /// Reclaim only this job's private trees, never an operator's packet.
    pub fn cleanup(&self, dir: &Path) -> Result<()> {
        let ticket = self.ticket()?;
        ensure!(dir.file_name() == Some(ticket.operation.as_ref()), "misplaced login receipt");
        files::private(dir)?;
        let accepted = self.receipt(&files::read(&dir.join("receipt.json"))?)?;
        ensure!(self.phase == if accepted { Phase::Accepted } else { Phase::Declined }, "inconsistent login receipt");
        for name in ["streams", "originals", "staging", guests::CONSUMED] {
            fastctx_platform::owned_directory::remove_tree(&dir.join(name))?;
        }
        for name in ["integration.json", "placement.json", "manifest.json"] {
            files::discard(&dir.join(name))?;
        }
        sync_directory(dir)?;
        Ok(())
    }

    pub fn receipt(&self, reply: &Signed) -> Result<bool> {
        let ticket = self.ticket()?;
        let receipt: Receipt = reply.open(&ticket.target.key, Domain::LoginReceipt)?;
        ensure!(
            receipt.operation == ticket.operation && receipt.offer == Digest(sha256(&self.offer.data.0)),
            "the receiver answered another transfer"
        );
        Ok(receipt.accepted)
    }
}

pub(super) fn pending(local: &Local) -> Result<Option<String>> {
    pending_job(local)?.map(|j| j.ticket().map(|t| t.operation)).transpose()
}

pub(super) fn pending_job(local: &Local) -> Result<Option<Job>> {
    files::optional(&local.pending())
}

/// Reports only local operation facts; no database, host or network calls.
pub fn status(operation: Option<&str>) -> Result<serde_json::Value> {
    let local = Local::here()?;
    let root = local.world.path().join(TRANSFERS);
    let mut jobs = Vec::new();
    if files::present(&root)? {
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !valid_operation(&name) || operation.is_some_and(|op| op != name) {
                continue;
            }
            let Some(job) = Job::load(&local, &name)? else { continue };
            let ticket = job.ticket()?;
            let receipt = entry.path().join("receipt.json");
            jobs.push(serde_json::json!({"operation":name,"agent":ticket.agent,"phase":job.phase,
                "from":ticket.source.name,"to":ticket.target.name,"packet":job.packet,
                "home":(ticket.target.key==local.key()?.public()).then(||local.home(&ticket)),
                "receipt":fs::exists(&receipt)?.then_some(receipt)}));
        }
    }
    if operation.is_some() {
        ensure!(!jobs.is_empty(), "no such transfer on this computer");
    }
    Ok(serde_json::json!({"pending":pending(&local)?,"transfers":jobs}))
}
