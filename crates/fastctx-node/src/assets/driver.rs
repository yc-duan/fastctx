//! One driver per hub. Full passes, retries when a source returns and
//! delayed reports share a clock. Only the driver advances library feeds.
use super::{Assets, session, standing};
use crate::Node;
use fastctx_net::link::{Link, Way};
use fastctx_platform::sync::Mutex;
use fastctx_types::MachineName;
use fastctx_types::access::HubId;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// Bound the delay from the first change, even if the stream never stops.
const REPORT_AFTER: Duration = Duration::from_secs(30);

struct Report {
    due: Instant,
    // A stream kept by its source moves no persistent change number at the hub.
    scopes: BTreeSet<String>,
}

#[derive(Default)]
pub(crate) struct Driver {
    pub(super) wake: Notify,
    pub(super) records: std::sync::atomic::AtomicBool,
    changed: Notify,
    report: Mutex<Option<Report>>,
    waiting: Mutex<HashMap<MachineName, Option<Way>>>,
}

/// The next report includes what went up, came down or finished fetching.
/// A push of one hub stream carries no library change number.
pub(super) fn later(assets: &Assets, hub: &HubId, scope: Option<&str>) {
    let Some(driver) = assets.drivers.lock().get(hub).cloned() else { return };
    let mut pending = driver.report.lock();
    let report = pending.get_or_insert_with(|| {
        driver.changed.notify_one();
        Report { due: Instant::now() + REPORT_AFTER, scopes: BTreeSet::new() }
    });
    if let Some(scope) = scope {
        report.scopes.insert(scope.to_string());
    }
}

/// Remember the route tried, even when the machine returned before the
/// failure was delivered. Object fetches can fail while the driver sleeps.
pub(super) fn missed(assets: &Assets, hub: &HubId, machine: &MachineName, tried: Option<Way>) {
    let Some(driver) = assets.drivers.lock().get(hub).cloned() else { return };
    fastctx_platform::readings::counter("sync.source.missed").add(1);
    driver.waiting.lock().insert(machine.clone(), tried);
    driver.changed.notify_one();
}

/// A periodic retry reached a source by the same way, without waiting
/// for a change of routes.
pub(super) fn reached(assets: &Assets, hub: &HubId, machine: &MachineName, route: &Option<Way>) {
    if let Some(driver) = assets.drivers.lock().get(hub).cloned() {
        let mut waiting = driver.waiting.lock();
        if waiting.get(machine) == Some(route) {
            waiting.remove(machine);
        }
    }
}

fn reopened(link: &Link, machine: &MachineName, tried: &Option<Way>) -> bool {
    link.way_to(machine).is_some_and(|way| Some(&way) != tried.as_ref())
}

impl Driver {
    fn returned(&self, assets: &Assets, hub: &HubId, link: &Link) -> bool {
        let mut back = Vec::new();
        self.waiting.lock().retain(|machine, tried| {
            if reopened(link, machine, tried) {
                back.push(machine.clone());
                false
            } else {
                link.view().member(machine).is_some()
            }
        });
        for machine in &back {
            assets.direct.returned(hub, machine);
        }
        !back.is_empty()
    }

    /// Neither an unrelated change of routes nor a partial report moves
    /// the deadline of the next full pass.
    pub(super) async fn wait(
        &self,
        node: Weak<Node>,
        hub: &HubId,
        duration: Duration,
        elapsed: &'static str,
    ) -> Option<&'static str> {
        let deadline = Instant::now() + duration;
        let mut ways = node.upgrade()?.ways.subscribe();
        loop {
            let active = node.upgrade()?;
            let assets = active.assets.as_ref()?;
            let Some(link) = active.link_of(hub) else { return Some("woken") };
            if self.returned(assets, hub, &link) {
                return Some("ways");
            }
            let waiting = !self.waiting.lock().is_empty();
            let due = self.report.lock().as_ref().map(|report| report.due);
            // A full pass may have reported in the meantime. Allow a
            // fresh report after its spacing instead of discarding one
            // that would have arrived just after it.
            let due = due.map_or(deadline, |due| {
                assets
                    .reported
                    .lock()
                    .get(hub)
                    .map_or(due, |(_, sent)| due.max(Instant::from_std(*sent) + REPORT_AFTER))
            });
            drop(active);
            tokio::select! {
                biased;
                () = tokio::time::sleep_until(deadline) => return Some(elapsed),
                () = self.wake.notified() => return Some("woken"),
                () = tokio::time::sleep_until(due) => {
                    let active = node.upgrade()?;
                    let Some(report) = self.report.lock().take() else { continue };
                    if let Err(why) = tell(&active, hub, &link, report).await {
                        active.log.line(format_args!("assets with {hub}: updating the report: {why}"));
                        return Some("report_failed");
                    }
                }
                () = self.changed.notified() => {},
                _ = ways.changed(), if waiting => {},
            }
        }
    }
}

/// A stream position alone cannot advance an owner's feed. Verify just
/// the affected libraries through Changes before reporting. The full-pass
/// feed follows the same rules for gaps, handovers and lost permissions.
async fn tell(node: &Arc<Node>, hub: &HubId, link: &Arc<Link>, report: Report) -> Result<(), String> {
    let Some(assets) = node.assets.as_ref() else { return Ok(()) };
    let Some((_, key)) = assets.current.lock().get(hub).copied() else { return Ok(()) };
    if !link.membership_active()
        || !link.keeps_asset_lines()
        || !node.link_of(hub).is_some_and(|current| Arc::ptr_eq(&current, link))
    {
        return Ok(());
    }
    fastctx_platform::readings::counter("sync.report.deferred").add(1);
    if !report.scopes.is_empty() && session::shared_elsewhere(node, hub).is_none() {
        let network = hub.to_string();
        let owners = session::blocking(&assets.library, move |library| {
            let mut owners = BTreeSet::new();
            for scope in report.scopes {
                let Some(held) = library.held_listing(&scope)? else { continue };
                let Ok(read) = serde_json::from_slice::<fastctx_types::assets::Descriptor>(&held.description) else {
                    continue;
                };
                if read.hub == network && library.feed(&network, &read.owner)?.is_some() {
                    owners.insert(read.owner);
                }
            }
            Ok(owners)
        })
        .await?;
        for owner in owners {
            let network = hub.to_string();
            let unpulled = session::blocking(&assets.library, move |library| library.unpulled_of(&network)).await?;
            session::feed(assets, hub, link, &key, &owner, &unpulled).await?;
        }
        // The feed can bring frames whose own push was lost.
        super::objects::lane(node, hub);
        if assets.more.lock().contains(hub) || !assets.listed.lock().contains_key(hub) {
            session::wake(node, hub, "report_more");
        }
    }
    standing::report(assets, hub, link).await
}
