//! Build the local status and the hub's report from the same snapshot.
//! No filesystem, service or network lookup holds the update-state lock.

use super::{AskedFile, Held, application, cache, dir, repair};
use crate::Node;
use fastctx_install::renewal::{self, Plan, read_json};
use fastctx_types::{
    kernel::later,
    renewal::Phase,
    update::{Asked, Failed, Kind, Manifest, Renewing, Report, State},
};
use std::path::PathBuf;

const RUNNING: &str = env!("CARGO_PKG_VERSION");

struct Snapshot {
    held: Held,
    state: State,
    kind: Kind,
    latest: Option<Manifest>,
    hubs: Vec<PathBuf>,
}

fn failure(plan: &Plan) -> Option<Failed> {
    let version = plan.error_version.as_ref().unwrap_or(&plan.candidate.build.version);
    if plan.phase != Phase::Failed || !later(version, RUNNING) {
        return None;
    }
    Some(Failed {
        version: version.clone(),
        target: fastctx_update::kernel::target(),
        why: plan.error.clone()?,
        reason: None,
    })
}

fn renewal_state(plan: Plan) -> Option<Renewing> {
    let version = plan.candidate.build.version;
    let done = plan.phase == Phase::Complete || (plan.phase == Phase::Failed && !later(&version, RUNNING));
    (!done).then_some(Renewing { version, phase: plan.phase, error: plan.error })
}

pub(super) fn renewing(node: &Node) -> Option<Renewing> {
    renewal::read(&node.root).ok().flatten().and_then(renewal_state)
}

fn read(node: &Node) -> Snapshot {
    let held = node.updates.held.lock().clone();
    let links: Vec<_> = node.links().into_iter().filter(|link| link.membership_active()).collect();
    let networks: Vec<_> = links.iter().filter_map(|link| link.update_network()).collect();
    let kind = if crate::managed::is_managed(node) {
        Kind::Managed
    } else if held.app.is_some() {
        Kind::App
    } else {
        Kind::Headless
    };
    let cache = cache(node);
    let cached = cache.manifests();
    let latest = cached.first().cloned();
    let hubs = fastctx_install::service::registered_hubs(&node.root).unwrap_or_default();
    let context = fastctx_update::state::Context {
        kind,
        connected: !links.is_empty(),
        policies_known: networks.len() == links.len(),
        hub_here: !hubs.is_empty(),
        networks,
        cached,
        activity: held.activity.clone(),
    };
    let plan = renewal::read(&node.root).ok().flatten();
    let failed = held.attempt.failed.clone().or_else(|| plan.as_ref().and_then(failure));
    let open = application::open();
    let retry_at = failed.as_ref().and_then(|failed| {
        let attempt = held.attempt.delay_for(failed);
        if open && application::handles(held.app.as_ref(), failed) && attempt.is_some() {
            return attempt?.next;
        }
        repair::retry_at(node, &failed.version).or_else(|| attempt.and_then(|delay| delay.next)).or_else(|| {
            plan.as_ref().filter(|p| p.candidate.build.version == failed.version).and_then(|p| p.retry.next)
        })
    });
    let state = fastctx_update::state::calculate(
        State {
            running: Some(RUNNING.to_owned()),
            settings: held.settings.clone(),
            chosen: held.chosen.clone(),
            looked: held.looked.clone(),
            fetching: held.fetching.clone(),
            failed,
            retry_at,
            kept: cache.kept(),
            app: held.app.clone(),
            kernel_target: fastctx_update::kernel::target(),
            renewing: plan.and_then(renewal_state),
            take: held.take.clone(),
            open,
            repair_supported: true,
            repair_routing: true,
            repair: repair::snapshot(node),
            ..State::default()
        },
        context,
    );
    Snapshot { held, state, kind, latest, hubs }
}

pub(crate) fn state(node: &Node) -> State {
    read(node).state
}

#[derive(serde::Deserialize)]
struct Named {
    id: fastctx_net::ids::HubId,
}

/// Only a locally registered hub can supply an on-disk release. Membership
/// and the package signature are checked separately at the destination.
pub(super) fn hosted(root: &std::path::Path) -> Vec<(fastctx_net::ids::HubId, fastctx_update::Cache)> {
    fastctx_install::service::registered_hubs(root)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|directory| {
            let named = read_json::<Named>(&directory.join("hub.json")).ok()??;
            Some((named.id, fastctx_update::Cache::new(directory.join("updates"))))
        })
        .collect()
}

pub(crate) fn report(node: &Node) {
    if !fastctx_platform::follows_releases() {
        return;
    }
    let Snapshot { held, state, kind, latest, hubs } = read(node);
    let mut found: Vec<_> = [held.looked.stable, held.looked.beta, latest].into_iter().flatten().collect();
    found.extend(held.looked.newer);
    found.sort_by_key(|manifest| std::cmp::Reverse(manifest.semver()));
    found.dedup_by(|a, b| a.version == b.version);
    let mut holds: Vec<_> =
        state.kept.into_iter().map(|p| fastctx_types::update::Held { version: p.version, target: p.target }).collect();
    if let (Some(app), Some(carried)) = (&held.app, &held.carried) {
        for triple in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
            if fastctx_platform::disk::is_file(carried.join(format!("fastctx-{triple}.tar.gz"))) {
                holds.push(fastctx_types::update::Held {
                    version: app.version.clone(),
                    target: format!("fastctx-{triple}"),
                });
            }
        }
    }
    let report = Report {
        kernel: RUNNING.to_owned(),
        app: held.app,
        github: held.looked.github,
        found,
        relays: held.settings.relays && held.started,
        holds,
        asked: None,
        hub_here: false,
        github_speed: held.github_speed,
        target: Some(state.kernel_target),
        package_progress: true,
        stage: state.stage,
        auto: state.auto_enabled.or(Some(state.auto)),
        auto_chosen: held.settings.chosen && kind != Kind::Managed,
        kind: Some(kind),
        github_at: held.looked.github_at,
        check_failure: held.looked.failure,
        checked_at: held.looked.at,
        checking: held.looked.checking,
        updates_view: true,
        repair_supported: true,
        repair: state.repair,
    };
    let hubs: Vec<_> = hubs
        .into_iter()
        .filter_map(|directory| read_json::<Named>(&directory.join("hub.json")).ok().flatten().map(|hub| hub.id))
        .collect();
    let asked = read_json::<AskedFile>(&dir(node).join("asked.json")).ok().flatten().filter(|a| a.from != RUNNING);
    for link in node.links() {
        let mut report = report.clone();
        let hub = link.membership().id;
        if let Some(asked) = asked.as_ref().filter(|asked| asked.hub == hub) {
            report.asked = Some(Asked { by: asked.by.clone(), from: asked.from.clone() });
        }
        report.hub_here = hubs.contains(&hub);
        link.report_versions(report);
    }
}
