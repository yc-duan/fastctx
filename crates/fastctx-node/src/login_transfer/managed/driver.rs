//! Only a small, authenticated maintenance request is scheduled while
//! the node runs. Requests outlive their initiating terminal. The receiving
//! node continues serving its users during the bulk transfer.
use super::*;
use super::{
    drain::drain,
    pull::{consent, receive, sender},
};
use crate::Node;
use fastctx_platform::disk;
use std::sync::atomic::Ordering;

pub(crate) fn online(node: &Arc<Node>) {
    if disk::is_file(active(&node.world)) {
        start(node);
    }
}

pub(super) fn start(node: &Arc<Node>) {
    if node.logins.moving_login.swap(true, Ordering::AcqRel) {
        return;
    }
    let working = node.clone();
    fastctx_platform::task::spawn(async move {
        let node = working;
        let result = fastctx_platform::task::guarded(work(&node)).await;
        if let Err(error) = result {
            node.log.line(format_args!("login transfer interrupted: {error}"));
        }
        node.logins.moving_login.store(false, Ordering::Release);
    });
}

async fn work(node: &Arc<Node>) {
    // Return the accepted request before the maintenance boundary.
    tokio::time::sleep(Duration::from_millis(700)).await;
    let result = blocking(|| Run::acquire(Local::here()?)).await;
    let mut run = match result {
        Ok(Some(run)) => run,
        Ok(None) => return,
        Err(e) => {
            node.log.line(format_args!("opening login transfer: {e:#}"));
            return;
        }
    };
    let result = advance(node, &mut run).await;
    if let Err(problem) = result {
        let detail = format!("{problem:#}");
        node.log.line(format_args!("login transfer {}: {detail}", run.spec.operation()));
        let _ = blocking(move || -> Result<()> {
            let why = Some(detail);
            if current(&run.local)?.as_ref() != Some(&run.spec) {
                return Ok(());
            }
            if run.spec.is_source(&run.local)? && state::pending(&run.local)?.is_none() {
                run.clear(Stage::Failed, why)
            } else {
                run.update(Stage::Failed, why)
            }
        })
        .await;
    }
}

async fn connected(node: &Arc<Node>, spec: &Bound) -> Result<Arc<Link>> {
    for _ in 0..120 {
        if let Some(link) = node.link_of(&spec.hub)
            && let Ok(view) = crate::authorization::current_view(&link)
        {
            spec.check(&view)?;
            return Ok(link);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    bail!("the local node could not confirm the network; retry when connected")
}

async fn advance(node: &Arc<Node>, run: &mut Run) -> Result<()> {
    let id = run.spec.operation().to_string();
    if run.spec.is_source(&run.local)? {
        let link = connected(node, &run.spec).await?;
        return drain(node, &link, run).await;
    }
    let job = state::Job::load(&run.local, &id)?;
    if let Some(job) = job.as_ref() {
        run.spec.check_ticket(&job.ticket()?)?;
        match job.phase {
            state::Phase::Installed | state::Phase::Accepted => {
                if job.phase == state::Phase::Installed {
                    let link = connected(node, &run.spec).await?;
                    run.spec.check(&link.view())?;
                }
                run.update(Stage::Activating, None)?;
                let mut last_step = Instant::now();
                let mut high = 0;
                let mut last = String::new();
                loop {
                    let mut progress = |count: usize| -> Result<()> {
                        if count > high {
                            high = count;
                            last_step = Instant::now();
                            if count.is_multiple_of(16) || run.status.rooms == Some(count as u64) {
                                run.update(Stage::Activating, Some(format!("{count} conversations verified")))?;
                            }
                        }
                        Ok(())
                    };
                    match super::super::activation::accept(node, id.clone(), &mut progress).await {
                        Ok(()) => {
                            run.status.detail = None;
                            run.status.received_home = Some(run.local.home(&job.ticket()?));
                            break;
                        }
                        Err(error) => {
                            let error = format!("{error:#}");
                            if last_step.elapsed() >= Duration::from_secs(300) {
                                bail!("{error}");
                            }
                            if error != last {
                                last = error;
                                run.update(Stage::Activating, Some(last.clone()))?;
                            }
                            tokio::time::sleep(Duration::from_secs(2)).await;
                        }
                    }
                }
                return confirm(node, run, true).await;
            }
            state::Phase::Declined => {
                let location = run.local.operation(&id)?;
                if !files::present(&location.join("receipt.json"))? {
                    let mut decided = state::Job::load(&run.local, &id)?.context("missing decision")?;
                    decided.decide(&run.local, false)?;
                }
                return confirm(node, run, false).await;
            }
            state::Phase::Installing => bail!("the node started with an unfinished offline install"),
            _ => bail!("an unrelated login job owns this id"),
        }
    }
    let link = connected(node, &run.spec).await?;
    receive(run, &link).await?;
    if !progress::cancelled(&run.local, &run.spec)? {
        consent(run, &link).await?;
    }
    drain(node, &link, run).await
}

async fn confirm(node: &Arc<Node>, run: &mut Run, accepted: bool) -> Result<()> {
    let ticket = run.spec.operation().to_string();
    let receipt = run.local.operation(&ticket)?.join("receipt.json");
    let original = run.status.detail.take();
    run.update(Stage::Confirming, original.clone())?;
    let signed: Signed = files::read(&receipt)?;
    for attempt in 0..180 {
        let (spec, decision) = (run.spec.clone(), signed.clone());
        let result = blocking(move || {
            let local = Local::here()?;
            let channel = spec.connect(&local)?;
            courier::answer(channel, decision)
        })
        .await;
        let end = if accepted { Stage::Finished } else { Stage::Declined };
        let acknowledged = if result.is_ok() {
            true
        } else if attempt % 3 == 1
            && let Some(link) = node.link_of(&run.spec.hub)
        {
            sender(&link, run).await.is_some_and(|r| r.stage == end)
        } else {
            false
        };
        if acknowledged {
            return fastctx_platform::roles::in_place("retiring the private login packet", || run.clear(end, original));
        }
        match result {
            Ok(()) => unreachable!(),
            Err(error) if attempt == 179 => {
                return Err(error.context("the decision is durable here; retry its acknowledgement"));
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(3)).await,
        }
    }
    unreachable!()
}

/// Keep the same executable and service registration, and release every
/// close-on-exec descriptor, especially database handles and the node lock.
/// If exec fails the service manager can perform the same restart.
pub(crate) fn restart(node: &Node) {
    if !node.logins.restart_for_login.load(Ordering::Acquire) {
        return;
    }
    crate::ending::flush_log(Duration::from_millis(450));
    use std::os::unix::process::CommandExt;
    let error = std::process::Command::new("/proc/self/exe").arg("node").arg("--dir").arg(&node.root).exec();
    node.log.line(format_args!("could not start login maintenance in the running service: {error}"));
}
