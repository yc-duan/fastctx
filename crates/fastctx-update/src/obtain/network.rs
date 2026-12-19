//! Prepare and resume a package obtained through one of this node's hubs.

use super::{Duration, FailureReason, Link, Log, PackageProgress, Path, Problem, Request, nearby, verified, watch};

use crate::pool::Providers;
use fastctx_net::link::Status;
use fastctx_net::link::versions::{PACKAGE_RESTARTING, PackageReady};
use std::sync::Arc;

/// An outage can start on the data socket before the control link
/// notices it. Keep the partial file with its source during reconnection.
const REJOIN: Duration = Duration::from_secs(120);

pub(super) async fn obtain(
    request: &Request,
    providers: Arc<Providers>,
    file: &Path,
    rejected: std::collections::HashMap<fastctx_net::ids::HubId, Problem>,
    shown: &super::Mutex<super::Shown<'_>>,
    log: &Log,
) -> Result<(), (Problem, bool)> {
    let mut failures = Vec::new();
    let mut unconnected = true;
    let mut links: Vec<_> =
        providers.links.iter().filter(|link| link.membership_active() && link.keeps_versions()).collect();
    links.sort_by_key(|link| !matches!(link.status(), Status::Online { .. }));
    for link in links {
        let line = || match link.status() {
            Status::Online { since, .. } => Some(since),
            _ => None,
        };
        let before = line();
        let mut progress = |received, total| shown.lock().tell(fastctx_types::update::Via::Network, received, total);
        let result = if let Some(problem) = rejected.get(link.hub()) {
            Err(problem.clone())
        } else if before.is_none() {
            Err(Problem::from("not connected to the hub"))
        } else {
            progress(0, request.package.size);
            from_hub(link, request, &providers, file, &mut progress, log).await
        };
        let Err(why) = result else { return Ok(()) };
        unconnected &= before.is_none() || line() != before;
        log(format!("bringing {} of {} through {}: {why}", request.target, request.version, link.hub_name()));
        failures.push(Problem::new(why.reason, format!("{}: {}", link.hub_name(), why.why)));
        // Never append another source to a partial file.
        match tokio::fs::remove_file(file).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err((Problem::new(FailureReason::Disk, error.to_string()), false)),
        }
    }
    let reason = if failures.iter().any(|problem| problem.reason == FailureReason::Signature) {
        FailureReason::Signature
    } else if failures.iter().any(|problem| problem.reason == FailureReason::Disk) {
        FailureReason::Disk
    } else {
        FailureReason::Other
    };
    let why = failures.iter().map(|problem| problem.why.as_str()).collect::<Vec<_>>().join("; ");
    Err((
        Problem::new(reason, if why.is_empty() { "no connected hub supplies packages".into() } else { why }),
        unconnected,
    ))
}

/// The hub may be queueing or fetching the package for many minutes.
/// Only time spent disconnected counts against the reconnect allowance.
async fn online(link: &Link, status: &mut watch::Receiver<Status>) -> Result<(), Problem> {
    let until = tokio::time::Instant::now() + REJOIN;
    while !matches!(*status.borrow_and_update(), Status::Online { .. }) {
        if !link.membership_active() || !matches!(tokio::time::timeout_at(until, status.changed()).await, Ok(Ok(()))) {
            return Err("the hub did not reconnect for the package".into());
        }
    }
    Ok(())
}

/// The reservation belongs to the control connection, including when a
/// transfer on a separate data stream resumes at an existing file offset.
async fn reserve(
    link: &Link,
    request: &Request,
    status: &mut watch::Receiver<Status>,
    resume: Option<(u64, u64)>,
    progress: &mut (dyn FnMut(u64, Option<u64>) + Send),
    log: &Log,
) -> Result<PackageReady, Problem> {
    let (version, target) = (&request.version, &request.target);
    let expected = resume.map(|(_, size)| size).or(request.package.size);
    let offset = resume.map_or(0, |(offset, _)| offset);
    let mut failures = 0;
    let mut restarting = None;
    let mut retry = Duration::from_secs(1);
    loop {
        online(link, status).await?;
        let (sender, mut preparation) = watch::channel(PackageProgress::default());
        let ask = link.ask_package_progress(version, target, Some(sender));
        tokio::pin!(ask);
        let mut reporting = true;
        let answer = loop {
            tokio::select! {
                result = &mut ask => break result,
                changed = preparation.changed(), if reporting => {
                    if changed.is_ok() {
                        let heard = *preparation.borrow_and_update();
                        progress(offset, expected.or(heard.total));
                    } else { reporting = false; }
                }
            }
        };
        let error = match answer {
            Ok(ready) if expected.is_some_and(|size| size != ready.size) => {
                return Err("the hub's package length disagrees with the requested package".into());
            }
            Ok(ready) => return Ok(ready),
            Err(error) => error,
        };
        if !link.membership_active() {
            return Err(error.into());
        }
        // A clean handover can refuse new reservations before the old
        // control connection closes. An ordinary negative answer on a
        // working link should let the next source try promptly.
        let switching = error == PACKAGE_RESTARTING;
        if switching {
            let began = restarting.get_or_insert_with(tokio::time::Instant::now);
            if began.elapsed() >= REJOIN {
                return Err(error.into());
            }
        } else {
            failures += 1;
            if failures > 3 {
                return Err(error.into());
            }
        }
        let restoring = switching || resume.is_some() || restarting.is_some() || failures > 1;
        let delay = if restoring { retry } else { Duration::from_secs(2) };
        if !status.has_changed().unwrap_or(true) {
            match tokio::time::timeout(delay, status.changed()).await {
                Ok(Ok(())) => {}
                Err(_) if restoring => {}
                _ => return Err(error.into()),
            }
        }
        retry = (retry * 2).min(Duration::from_secs(10));
        log(format!("asking {} again for {target} of {version} at {offset} bytes: {error}", link.hub_name()));
    }
}

/// A hub may fill its on-disk cache while this machine waits for it.
pub(super) async fn from_hub(
    link: &Link,
    request: &Request,
    providers: &Providers,
    file: &Path,
    progress: &mut (dyn FnMut(u64, Option<u64>) + Send),
    log: &Log,
) -> Result<(), Problem> {
    let (version, target) = (&request.version, &request.target);
    let mut status = link.subscribe();
    let mut ready_now = reserve(link, request, &mut status, None, progress, log).await?;
    let size = ready_now.size;
    if let Some((hub, cache)) = providers.hubs.iter().find(|(hub, _)| hub == link.hub())
        && nearby::copy(request, hub, cache, file, log).await?
    {
        progress(size, Some(size));
        return Ok(());
    }
    let mut previous = 0;
    let mut retry = Duration::from_millis(500);
    let mut attempts = 0;
    loop {
        let mut received = previous;
        let result = link
            .package_with_reason(version, target, size, file, &mut |at, _| {
                received = at;
                progress(at, Some(size));
            })
            .await;
        let Err(problem) = result else { break };
        attempts += 1;
        if received == size && problem.reason != FailureReason::Disk {
            // The last acknowledgement can be cut off by a restart.
            // Accept only a local file whose signature and version verify.
            break;
        }
        if received > previous {
            retry = Duration::from_millis(500);
            attempts = 0;
        }
        if matches!(problem.reason, FailureReason::Disk | FailureReason::Signature)
            || !link.membership_active()
            || attempts >= 16
        {
            return Err(problem);
        }
        log(format!("resuming {target} of {version} from {} at {received}/{size} bytes: {problem}", link.hub_name()));
        previous = received;
        tokio::time::sleep(retry).await;
        retry = (retry * 2).min(Duration::from_secs(10));
        // A restart can refuse the data connection first, before the
        // control link changes. Recheck the reservation on repeated
        // refusals, and do not start more data requests without it.
        if status.has_changed().unwrap_or(true) || attempts == 2 {
            ready_now = reserve(link, request, &mut status, Some((received, size)), progress, log).await?;
        } else if received == 0 && attempts >= 4 {
            return Err(problem);
        }
    }
    drop(ready_now);
    verified(file, &request.package.signature, version).await
}
