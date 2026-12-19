//! The sources of one device's package acquisition, timed from its request.

use fastctx_platform::sync::Mutex;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fastctx_net::link::Link;
use fastctx_types::update::{FailureReason, Manifest, PackageProgress, Problem, SourceFailure, Via};
use tokio::sync::watch;

use crate::Cache;
use crate::pace::{Pace, Verdict};
use crate::pool::{Local, Log, Request, Sources};
mod nearby;
mod network;

/// Bytes delivered here by a source; subscribers see the leading active source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub via: Via,
    pub received: u64,
    pub total: Option<u64>,
}

/// Source progress and terminal failure are distinct owner events.
pub(crate) enum SourceEvent {
    Progress(Progress),
    Failed(Via, Problem),
}

/// A verified package and the speed of its local GitHub download, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    pub path: PathBuf,
    pub github_speed: Option<u64>,
    pub github_at: Option<jiff::Timestamp>,
}

/// Obtains a package with a process-wide owner for each destination path.
/// Nodes use their own `Pool` so helpers and local callers share that owner.
pub async fn obtain(
    cache: &Cache,
    manifest: &Manifest,
    target: &str,
    links: &[&Link],
    network_now: bool,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Brought, Problem> {
    static POOL: std::sync::OnceLock<crate::pool::Pool> = std::sync::OnceLock::new();
    let logger = links.first().map(|link| (*link).clone());
    let log: Log = std::sync::Arc::new(move |message| {
        if let Some(link) = &logger {
            link.log_package(message);
        } else {
            eprintln!("{message}");
        }
    });
    let sources = Sources { links, network_now, ..Sources::default() };
    POOL.get_or_init(Default::default).obtain(cache, manifest, target, sources, progress, log).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run(
    cache: &Cache,
    request: &Request,
    hub_file: &Path,
    local_file: &Path,
    local: watch::Receiver<Local>,
    progress: &mut (dyn FnMut(SourceEvent) + Send),
    log: &Log,
) -> Result<Brought, Problem> {
    let package = &request.package;
    let version = &request.version;
    let target = &request.target;
    let mut rejected = std::collections::HashMap::new();
    let started = Instant::now();
    let github_pace = Mutex::new(Pace::new(started));
    let github_total = Mutex::new(package.size);
    let shown = Mutex::new(Shown { progress });
    let mut github_heard = |received, total: Option<u64>| {
        let total = total.or(package.size);
        github_pace.lock().heard(Instant::now(), received);
        *github_total.lock() = total;
        shown.lock().tell(Via::Github, received, total);
    };
    let local_source = local.clone();
    let github = async {
        let source = local_source.borrow().clone();
        let downloaded = source.carried.is_none();
        let speed = if let Some(carried) = source.carried {
            tokio::fs::copy(&carried, local_file)
                .await
                .map_err(|error| Problem::new(FailureReason::Disk, format!("{}: {error}", carried.display())))?;
            None
        } else {
            let url = package.url.as_deref().ok_or("the release publishes it nowhere else")?;
            crate::download::patiently_checked(url, local_file, &mut github_heard, None).await?
        };
        verified(local_file, &package.signature, version).await?;
        Ok::<_, Problem>((speed, downloaded.then(jiff::Timestamp::now)))
    };
    tokio::pin!(github);
    // GitHub first, judged patiently; the network joins once GitHub fails or
    // goes too slowly, or at once where the last check could not reach it.
    let mut hub = None;
    let mut github_going = true;
    let mut next_network = Instant::now();
    let mut retry_network = true;
    let mut hub_tried = false;
    let mut last_providers = None;
    let mut disconnected_since: Option<Instant> = None;
    let mut failures = Vec::new();
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let deadline = tokio::time::sleep(Duration::from_secs(45 * 60));
    tokio::pin!(deadline);
    loop {
        let verdict = github_pace.lock().verdict(Instant::now(), *github_total.lock());
        let providers = local.borrow().network.clone();
        // A client can join after a helper started or before a hub
        // advertised its version cache on a new connection.
        if hub.is_none()
            && let Some(providers) = &providers
            && last_providers.as_ref().is_none_or(|prior| !std::sync::Arc::ptr_eq(providers, prior))
        {
            last_providers = Some(providers.clone());
            retry_network = true;
            hub_tried = false;
            next_network = Instant::now();
            for (id, cache_here) in &providers.hubs {
                if rejected.contains_key(id)
                    || !providers.links.iter().any(|link| link.membership_active() && link.hub() == id)
                {
                    continue;
                }
                match nearby::copy(request, id, cache_here, hub_file, log).await {
                    Ok(true) => {
                        let path =
                            cache.keep(version, target, hub_file).map_err(|e| Problem::new(FailureReason::Disk, e))?;
                        return Ok(Brought { path, github_speed: None, github_at: None });
                    }
                    Ok(false) => {}
                    Err(error) if error.reason == FailureReason::Signature => {
                        rejected.insert(id.clone(), error);
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        let available = providers
            .as_ref()
            .is_some_and(|network| network.links.iter().any(|link| link.membership_active() && link.keeps_versions()));
        if hub.is_none()
            && retry_network
            && available
            && Instant::now() >= next_network
            && let Some(network) = providers
            && (network.immediate || !github_going || verdict != Verdict::Promising)
        {
            hub_tried = true;
            log(format!(
                "bringing {target} of {version}: starting the network source; GitHub active={github_going}, pace={verdict:?}"
            ));
            hub = Some(Box::pin(network::obtain(request, network, hub_file, rejected.clone(), &shown, log)));
        }
        tokio::select! {
            result = async { hub.as_mut().expect("active network source").await }, if hub.is_some() => {
                hub = None;
                let (result, unconnected) = match result {
                    Ok(()) => (cache.keep(version, target, hub_file).map_err(|e| Problem::new(FailureReason::Disk, e)), false),
                    Err((why, unconnected)) => (Err(why), unconnected),
                };
                match result {
                    Ok(path) => return Ok(Brought { path, github_speed: None, github_at: None }),
                    Err(why) => {
                        log(format!("bringing {target} of {version} from the network: {why}"));
                        shown.lock().failed(Via::Network, why.clone());
                        // A stalled direct transfer may outlive a hub restart.
                        // Retry transient failures, but never loop on a bad
                        // signature or a local disk error.
                        retry_network = !matches!(why.reason, FailureReason::Signature | FailureReason::Disk);
                        next_network = Instant::now() + if unconnected { Duration::from_secs(3) } else { Duration::from_secs(45) };
                        if unconnected {
                            disconnected_since.get_or_insert_with(Instant::now);
                        } else {
                            disconnected_since=None;
                        }
                        failures.retain(|(via, _, _)| *via != Via::Network);
                        failures.push((Via::Network, why, unconnected));
                    }
                }
            }
            result = &mut github, if github_going => {
                github_going = false;
                match result.and_then(|(speed, github_at)| cache.keep(version, target, local_file).map_err(|e| Problem::new(FailureReason::Disk, e)).map(|path| Brought { path, github_speed: speed, github_at })) {
                    Ok(brought) => return Ok(brought),
                    Err(why) => {
                        log(format!("bringing {target} of {version} from the local source: {why}"));
                        shown.lock().failed(Via::Github, why.clone());
                        failures.push((Via::Github, why, false));
                    }
                }
            }
            _ = tick.tick() => {}
            () = &mut deadline => return Err(Problem::new(FailureReason::Sources { sources: sources(&failures) }, format!("bringing {target} of {version} took more than 45 minutes"))),
        }
        if hub.is_none() && !github_going && (hub_tried || !available) {
            if local
                .borrow()
                .network
                .as_ref()
                .is_some_and(|p| last_providers.as_ref().is_none_or(|prior| !std::sync::Arc::ptr_eq(p, prior)))
            {
                continue;
            }
            if available && retry_network && disconnected_since.is_some_and(|at| at.elapsed() < Duration::from_secs(30))
            {
                continue;
            }
            let reason = if failures.iter().any(|(_, p, _)| p.reason == FailureReason::Signature) {
                FailureReason::Signature
            } else if failures.iter().any(|(_, p, _)| p.reason == FailureReason::Disk) {
                FailureReason::Disk
            } else {
                FailureReason::Sources { sources: sources(&failures) }
            };
            let why = failures.iter().map(|(via, p, _)| format!("{via:?}: {}", p.why)).collect::<Vec<_>>().join("; ");
            return Err(Problem::new(reason, why));
        }
    }
}

fn sources(failures: &[(Via, Problem, bool)]) -> Vec<SourceFailure> {
    failures
        .iter()
        .map(|(via, problem, unconnected)| SourceFailure {
            via: *via,
            why: problem.why.clone(),
            unconnected: *unconnected,
        })
        .collect()
}

/// `verify::file` on a blocking thread: reading a whole package to check
/// its signature holds no async worker meanwhile.
async fn verified(path: &Path, signature: &str, version: &str) -> Result<(), Problem> {
    let (path, signature, version) = (path.to_path_buf(), signature.to_string(), version.to_string());
    tokio::task::spawn_blocking(move || crate::verify::file(&path, &signature, &version))
        .await
        .map_err(|error| Problem::new(FailureReason::Signature, format!("checking the package's signature: {error}")))?
        .map_err(|why| Problem::new(FailureReason::Signature, why))
}

struct Shown<'a> {
    progress: &'a mut (dyn FnMut(SourceEvent) + Send),
}

impl Shown<'_> {
    fn failed(&mut self, via: Via, problem: Problem) {
        (self.progress)(SourceEvent::Failed(via, problem));
    }

    fn tell(&mut self, via: Via, received: u64, total: Option<u64>) {
        (self.progress)(SourceEvent::Progress(Progress { via, received, total }));
    }
}
