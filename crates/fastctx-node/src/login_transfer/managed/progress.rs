//! A status file records a phase, not permission. The active operation
//! and its immutable routing facts come only from the device's signed intent.
use super::*;
use fastctx_platform::durable_file::sync_directory;

pub(super) struct Run {
    pub local: Local,
    pub spec: Bound,
    pub status: Progress,
    _lock: FileLock,
    closed: bool,
}

fn file(world: &WorldDir, id: &str) -> Result<PathBuf> {
    ensure!(valid_operation(id), "invalid transfer id");
    Ok(base(world).join(format!("{id}.json")))
}

fn intent(world: &WorldDir, id: &str) -> Result<PathBuf> {
    ensure!(valid_operation(id), "invalid transfer id");
    Ok(base(world).join(format!("{id}.intent")))
}

pub(super) fn bound(local: &Local, view: &View, asker: &crate::admission::Asker, id: &str) -> Result<Bound> {
    let kept: Signed = files::read(&intent(&local.world, id)?)?;
    let key = local.key()?.public();
    let spec: Bound = kept.open(&key, Domain::LoginIntent)?;
    let here = if spec.source.key == key { &spec.source } else { &spec.target };
    ensure!(
        spec.operation() == id
            && spec.hub == view.hub
            && spec.owner == asker.account
            && view.account(&asker.account).is_some_and(|a| a.opened == spec.opened)
            && view.me().is_some_and(|m| m.key == here.key && m.added == here.added)
            && view.member(&asker.machine).is_some_and(|m| m.key != spec.source.key && m.key != spec.target.key),
        "only a third private computer of this transfer's owner can observe or change it"
    );
    Ok(spec)
}

pub(super) fn authorize(local: &Local, view: &View, asker: &crate::admission::Asker, id: &str) -> Result<Progress> {
    let spec = bound(local, view, asker, id)?;
    let report = observed(local, &spec)?;
    ensure!(report.registration == spec.registration()?.to_string(), "the transfer status is for another registration");
    Ok(report)
}

// The intent and its first report are prepared before active.json is
// published. An interrupted preparation owns nothing. Never tell the
// receiver to wait for a sender that has no work to resume.
pub(super) fn observed(local: &Local, spec: &Bound) -> Result<Progress> {
    let id = spec.operation();
    let mut report = get(&local.world, id)?;
    if matches!(report.stage, Stage::Draining | Stage::Waiting) && current(local)?.as_ref() != Some(spec) {
        // Serialize with begin and clear, then re-read. An in-flight
        // publication must not be mistaken for an abandoned operation.
        let _guard = guard(local)?;
        report = get(&local.world, id)?;
        if matches!(report.stage, Stage::Draining | Stage::Waiting) && current(local)?.as_ref() != Some(spec) {
            ensure!(state::pending(local)?.as_deref() != Some(id), "the offline handoff is still pending");
            report.stage = Stage::Failed;
            report.detail = Some("the initial request was interrupted before scheduling; no offer was made".into());
        }
    }
    report.free = fastctx_platform::space::available(&local.places.root)?;
    Ok(report)
}

// Closed and the terminal progress are one atomic publication. Failed
// alone is not a terminal mark: the operator may still be able to retry.
#[derive(Serialize, Deserialize)]
struct Report {
    #[serde(flatten)]
    status: Progress,
    #[serde(default)]
    closed: bool,
}

pub(super) fn known(world: &WorldDir, id: &str) -> Result<bool> {
    files::present(&file(world, id)?)
}

pub(super) fn get(world: &WorldDir, id: &str) -> Result<Progress> {
    let report: Progress = files::read(&file(world, id)?)?;
    ensure!(report.operation == id, "invalid transfer status");
    Ok(report)
}

pub(super) fn save(world: &WorldDir, status: &Progress) -> Result<()> {
    files::write(&file(world, &status.operation)?, status)
}

pub(super) fn guard(local: &Local) -> Result<FileLock> {
    FileLock::try_acquire(&base(&local.world).join(".lock"))?.context("login maintenance is already running")
}

pub(super) fn cancelled(local: &Local, spec: &Bound) -> Result<bool> {
    files::present(&base(&local.world).join(format!("{}.cancel", spec.operation())))
}

pub(super) fn cancel(local: &Local, spec: &Bound) -> Result<()> {
    files::write(&base(&local.world).join(format!("{}.cancel", spec.operation())), &true)
}

impl Run {
    pub fn initial(local: &Local, spec: &Bound) -> Result<Progress> {
        let machine = if spec.is_source(local)? { spec.source.name.clone() } else { spec.target.name.clone() };
        Ok(Progress {
            storage: None,
            operation: spec.operation().into(),
            machine,
            source: spec.source.name.clone(),
            destination: spec.target.name.clone(),
            agent: spec.login.agent.clone(),
            address: spec.address(),
            registration: spec.registration()?.to_string(),
            stage: Stage::Ready,
            bytes: 0,
            total: None,
            files: 0,
            rooms: None,
            estimate: None,
            remaining: None,
            received_home: None,
            archived: None,
            grants: None,
            guests: None,
            identity: None,
            free: fastctx_platform::space::available(&local.places.root)?,
            detail: None,
        })
    }

    pub fn begin(local: Local, spec: Bound, mut status: Progress) -> Result<Self> {
        prepare(&local)?;
        let guard = guard(&local)?;
        ensure!(current(&local)?.is_none() && state::pending(&local)?.is_none(), "finish the pending transfer first");
        ensure!(
            !files::present(&file(&local.world, spec.operation())?)?
                && !files::present(&intent(&local.world, spec.operation())?)?
                && !files::present(&spec.packet(&local))?
                && !files::present(&local.operation(spec.operation())?)?,
            "that operation id has already been used"
        );
        status.stage = if spec.is_source(&local)? { Stage::Draining } else { Stage::Waiting };
        let run = Self { local, spec, status, _lock: guard, closed: false };
        let signed = Signed::new(&run.local.key()?, Domain::LoginIntent, &run.spec);
        files::write(&intent(&run.local.world, run.spec.operation())?, &signed)?;
        run.keep()?;
        files::write(&active(&run.local.world), &signed)?;
        Ok(run)
    }

    pub fn acquire(local: Local) -> Result<Option<Self>> {
        let guard = guard(&local)?;
        let spec = current(&local)?.context("there is no active login transfer")?;
        let Report { status, closed } = files::read(&file(&local.world, spec.operation())?)?;
        ensure!(
            status.operation == spec.operation() && status.registration == spec.registration()?.to_string(),
            "the registration of this transfer changed"
        );
        if closed || matches!(status.stage, Stage::Finished | Stage::Declined) {
            // The private packet was already removed, and the offline
            // journal (not the report) has already released this machine.
            ensure!(
                state::pending(&local)?.is_none() && !files::present(&spec.packet(&local))?,
                "the offline transfer has not released its data"
            );
            files::discard(&active(&local.world))?;
            return Ok(None);
        }
        Ok(Some(Self { local, spec, status, _lock: guard, closed: false }))
    }

    pub fn describe(&mut self, ticket: &Ticket, manifest: &Manifest) {
        self.status.rooms = Some(manifest.rooms.len() as u64);
        self.status.archived = Some(manifest.rooms.iter().filter(|r| r.archived).count() as u64);
        self.status.guests = Some(manifest.rooms.iter().filter(|r| r.guest).count() as u64);
        self.status.grants = Some(ticket.grants.len() as u64);
    }

    pub fn keep(&self) -> Result<()> {
        ensure!(!self.closed, "the transfer has already ended");
        save(&self.local.world, &self.status)
    }
    pub fn update(&mut self, stage: Stage, why: Option<String>) -> Result<()> {
        self.status.stage = stage;
        self.status.detail = why.map(|message| message.chars().take(1200).collect());
        self.keep()
    }
    pub fn remove_packet(&self) -> Result<()> {
        ensure!(state::pending(&self.local)?.is_none(), "the offline transfer still owns this machine");
        let path = self.spec.packet(&self.local);
        if files::present(&path)? {
            files::private(&path)?;
            fastctx_platform::owned_directory::remove_tree(&path)?;
            sync_directory(path.parent().context("packet parent")?)?;
        }
        Ok(())
    }

    pub fn clear(&mut self, stage: Stage, why: Option<String>) -> Result<()> {
        ensure!(matches!(stage, Stage::Failed | Stage::Finished | Stage::Declined), "the operation is not finished");
        self.remove_packet()?;
        if !self.closed {
            self.status.stage = stage;
            self.status.detail = why.map(|message| message.chars().take(1200).collect());
            let report = Report { status: self.status.clone(), closed: true };
            files::write(&file(&self.local.world, self.spec.operation())?, &report)?;
            self.closed = true;
        }
        files::discard(&active(&self.local.world))?;
        Ok(())
    }
}
