//! A node enters maintenance by executing the same kernel again. A
//! transfer that owns the offline lock must resume before normal startup.
//! Before issuing an offer or committing to an install we can still fail
//! safely and return the ordinary node to service.
use super::*;
use state::{Job, Phase};
use std::{
    io::{self, Write},
    thread,
};

pub fn before_node(root: &Path, idle: Idle<'_>) -> Result<()> {
    if !files::present(&active(&WorldDir::under(root)))? {
        return Ok(());
    }
    let local = Local::here()?;
    ensure!(local.places.root == root, "the operator has a different Fastctx root");
    let Some(mut run) = Run::acquire(local)? else { return Ok(()) };
    if let Some(id) = state::pending(&run.local)? {
        ensure!(id == run.spec.operation(), "a different login operation is pending");
    }
    if run.spec.is_source(&run.local)? {
        if run.status.stage == Stage::Draining && state::pending(&run.local)?.is_none() {
            return Ok(());
        }
        if let Err(error) = source(&mut run, idle) {
            if state::pending(&run.local)?.is_some() {
                return Err(error);
            }
            run.clear(Stage::Failed, Some(format!("{error:#}")))?;
        }
    } else if (run.status.stage == Stage::Installing || state::pending(&run.local)?.is_some())
        && let Err(error) = install(&mut run)
    {
        if state::pending(&run.local)?.is_some() {
            return Err(error);
        }
        run.update(Stage::Failed, Some(format!("{error:#}")))?;
    }
    Ok(())
}

fn installed(run: &mut Run) -> Result<()> {
    let job = Job::load(&run.local, run.spec.operation())?.context("missing installation journal")?;
    let ticket = job.ticket()?;
    run.spec.check_ticket(&ticket)?;
    ensure!(
        job.phase == Phase::Installed && job.packet == run.spec.packet(&run.local),
        "the receiver has not completed the installation"
    );
    // The final directories and the activation journal are durable. The
    // source still holds its fenced copy until it gets a signed answer.
    manifest(&job.folder(&run.local)?, &ticket)?;
    run.remove_packet()?;
    run.update(Stage::Activating, None)
}

fn install(run: &mut Run) -> Result<()> {
    if let Some(pending) = state::pending_job(&run.local)? {
        run.spec.check_ticket(&pending.ticket()?)?;
        // The staging journal is self-contained once it owns startup.
        // Recovery never needs a second download or a working old host.
        arrival::resume()?;
        return installed(run);
    }
    if Job::load(&run.local, run.spec.operation())?.is_some_and(|job| job.phase == Phase::Installed) {
        return installed(run);
    }
    let from = run.spec.source.name.clone();
    let packet = run.spec.packet(&run.local);
    let file = packet.join("offer.json");
    let offer: Signed = files::read(&file)?;
    let ticket = run.local.verify(&offer, true)?;
    run.spec.check_ticket(&ticket)?;
    if let Ok(manifest) = manifest(&packet, &ticket) {
        run.describe(&ticket, &manifest);
        run.keep()?;
    }
    let committed = Job::load(&run.local, run.spec.operation())?.is_some_and(|j| j.phase != Phase::Declined);
    if !committed && progress::cancelled(&run.local, &run.spec)? {
        arrival::decline(&from, &file)?;
        return run.update(Stage::Confirming, run.status.detail.clone());
    }
    match arrival::managed(&from, &run.spec, &packet) {
        Ok(_) => installed(run),
        Err(error) => {
            if state::pending(&run.local)?.is_some()
                || Job::load(&run.local, run.spec.operation())?.is_some_and(|j| j.phase != Phase::Declined)
            {
                return Err(error);
            }
            // No rename or record import can happen before the durable
            // installation lock. Only this side of that line can decline.
            arrival::decline(&from, &file)?;
            run.update(Stage::Confirming, Some(format!("not installed: {error:#}")))
        }
    }
}

fn wait_idle(run: &Run, idle: Idle<'_>) -> Result<()> {
    let p = profiles::snapshot(&run.local.places, &run.spec.login.agent, &run.spec.login.home)?;
    ensure!(run.status.identity.as_ref() == Some(&identity(&p)?), "the login directory changed after preflight");
    let assisted = native::assisted(&run.local.world, &p)?;
    let wait = Instant::now();
    loop {
        match scope::idle_home(&p, assisted.as_deref(), idle) {
            Ok(()) => return Ok(()),
            Err(error) if wait.elapsed() >= Duration::from_secs(45) => return Err(error),
            Err(_) => thread::sleep(Duration::from_millis(800)),
        }
    }
}

fn packet(run: &mut Run, idle: Idle<'_>) -> Result<Job> {
    let path = run.spec.packet(&run.local);
    let id = run.spec.operation();
    if state::pending(&run.local)?.is_none() {
        // Interrupted before issuing a ticket. Only remove this intent's
        // private unpublished staging area, never a user-supplied path.
        ensure!(Job::load(&run.local, id)?.is_none(), "the last handoff already has a decision");
        if files::present(&path)? {
            files::private(&path)?;
            fastctx_platform::owned_directory::remove_tree(&path)?;
        }
        run.spec.check(&run.local.view()?)?;
        wait_idle(run, idle)?;
        outgoing::start(run.spec.selection(), &path, idle, Some(id))?;
    } else {
        arrival::resume()?;
    }
    let job = Job::load(&run.local, id)?.context("the export journal is missing")?;
    run.spec.check_ticket(&job.ticket()?)?;
    ensure!(job.phase == Phase::Exported && job.packet == path, "the export is not transferable");
    let ticket = job.ticket()?;
    run.describe(&ticket, &manifest(&job.packet, &ticket)?);
    run.update(Stage::Sending, None)?;
    Ok(job)
}

fn complete(run: &mut Run, file: &Path, idle: Idle<'_>) -> Result<()> {
    let id = run.spec.operation();
    let job = Job::load(&run.local, id)?.context("missing transfer journal")?;
    run.spec.check_ticket(&job.ticket()?)?;
    let accepted = job.receipt(&files::read(file)?)?;
    retire::finish(id, file, idle)?;
    run.clear(if accepted { Stage::Finished } else { Stage::Declined }, None)
}

fn source(run: &mut Run, idle: Idle<'_>) -> Result<()> {
    let file = run.local.operation(run.spec.operation())?.join("received.json");
    if files::present(&file)? {
        return complete(run, &file, idle);
    }
    let port = Port::bind(run.spec.address()).context("opening the registered direct port")?;
    let key = run.local.key()?;
    let binding = run.spec.registration()?;
    let mut outgoing = None;
    let waiting = Instant::now();
    let required = state::pending(&run.local)?.is_some();
    loop {
        if !required && outgoing.is_none() && waiting.elapsed() > Duration::from_secs(120) {
            bail!("the authenticated receiver did not connect; nothing has been handed off")
        }
        let mut channel = match port.accept(&key, &run.spec.target.key, &binding) {
            Ok(channel) => channel,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(160));
                continue;
            }
            // Ordinary data links may still be trying this address.
            Err(_) => {
                thread::sleep(Duration::from_millis(60));
                continue;
            }
        };
        let Ok(request) = courier::get::<_, courier::Request>(&mut channel) else { continue };
        match request {
            courier::Request::Download => {
                if outgoing.is_none() {
                    match packet(run, idle) {
                        Ok(job) => outgoing = Some(job),
                        Err(error) => {
                            if state::pending(&run.local)?.is_none() {
                                let _ = courier::refuse(&mut channel, &format!("{error:#}"));
                            }
                            return Err(error);
                        }
                    }
                }
                let job = outgoing.as_ref().context("missing export")?;
                let mut report = run.status.clone();
                let sent = courier::send(&run.local, &mut channel, job, |position, total| {
                    report.files = position.files;
                    report.bytes = position.bytes;
                    report.total = Some(total);
                    report.detail = None;
                    progress::save(&run.local.world, &report)
                });
                run.status = report;
                if let Err(error) = sent {
                    let _ = run.update(Stage::Sending, Some(format!("waiting for the receiver to resume: {error:#}")));
                }
            }
            courier::Request::Decision { receipt } => {
                let Some(job) = Job::load(&run.local, run.spec.operation())? else { continue };
                run.spec.check_ticket(&job.ticket()?)?;
                if job.receipt(&receipt).is_err() {
                    continue;
                }
                files::write(&file, &receipt)?;
                // Persist the decision before acknowledging it. After this
                // point the source can finish even if the receiver is gone.
                let _ = courier::put(&mut channel, &true).and_then(|()| Ok(channel.flush()?));
                drop(channel);
                drop(port);
                return complete(run, &file, idle);
            }
        }
    }
}
