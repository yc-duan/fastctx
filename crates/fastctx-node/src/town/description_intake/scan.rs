//! Detect changes locally. A slow project write continues independently
//! of commands and other projects. If another scan sees changes during a
//! submission, look again before releasing that project.

use crate::town::description;
use crate::{
    Node,
    ledger::names::Place,
    replicas::intake::{Answering, SENT_WITHIN},
};
use fastctx_platform::{sync::Mutex, task};
use fastctx_types::TownName;
use futures_util::{StreamExt, stream};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

#[derive(Default)]
pub(crate) struct Scans(Mutex<HashMap<TownName, Active>>);

struct Active {
    running: Weak<()>,
    again: Option<Answering>,
}

impl Scans {
    fn claim(&self, town: &TownName, answering: Answering) -> Option<Arc<()>> {
        let mut active = self.0.lock();
        if let Some(prior) = active.get_mut(town)
            && prior.running.strong_count() != 0
        {
            if prior.again != Some(Answering::Command) {
                prior.again = Some(answering);
            }
            return None;
        }
        let running = Arc::new(());
        active.insert(town.clone(), Active { running: Arc::downgrade(&running), again: None });
        Some(running)
    }

    fn next(&self, town: &TownName) -> Option<Answering> {
        let mut active = self.0.lock();
        let again = active.get_mut(town)?.again.take();
        if again.is_none() {
            active.remove(town);
        }
        again
    }
}

fn changed(node: &Node) -> std::io::Result<Vec<(TownName, Place)>> {
    let mut changed = Vec::new();
    for town in node.world.towns()? {
        if !description::kept_here(&node.world, &town) || super::unchanged(&description::path(&node.world, &town)) {
            continue;
        }
        match crate::ledger::names::place(&node.world, &town) {
            Ok(Some(place)) => changed.push((town, place)),
            Ok(None) => {}
            Err(error) => node.log.line(format_args!("locating project {town}: {error}")),
        }
    }
    Ok(changed)
}

async fn publish(node: &Arc<Node>, town: TownName, place: Place, mut answering: Answering) {
    loop {
        if let Err(failure) = super::take_in(node, &town, answering).await {
            let file = description::path(&node.world, &town);
            let line = format!("{}: could not synchronize the local description: {}", file.display(), failure.message);
            node.log.line(format_args!("{line}"));
            node.replicas.told.push_project(&place, line);
        }
        let Some(next) = node.replicas.descriptions.next(&town) else { return };
        answering = next;
    }
}

pub(crate) async fn take_in_all(node: &Arc<Node>, answering: Answering) {
    let reading = node.clone();
    let candidates = match task::blocking(move || changed(&reading)).await {
        Ok(towns) => towns,
        Err(error) => {
            node.log.line(format_args!("checking project descriptions: {error}"));
            return;
        }
    };
    let mut pending = Vec::new();
    let mut work = Vec::new();
    for (town, place) in candidates {
        if let Some(claim) = node.replicas.descriptions.claim(&town, answering) {
            pending.push((town.clone(), place.clone(), Arc::downgrade(&claim)));
            work.push((town, place, claim));
        }
    }
    if work.is_empty() {
        return;
    }
    let working = node.clone();
    let submitted = task::spawn(async move {
        stream::iter(work)
            .for_each_concurrent(4, |(town, place, claim)| {
                let node = &working;
                async move {
                    publish(node, town, place, answering).await;
                    drop(claim);
                }
            })
            .await;
    });
    let result = match answering {
        Answering::Nobody => submitted.await,
        Answering::Command => match tokio::time::timeout(SENT_WITHIN, submitted).await {
            Ok(result) => result,
            Err(_) => {
                for (town, place, task) in pending {
                    if task.strong_count() > 0 {
                        let file = description::path(&node.world, &town);
                        let line = format!("{}: description saved locally; synchronization is pending", file.display());
                        node.replicas.told.pending_project(place, line, task);
                    }
                }
                return;
            }
        },
    };
    if let Err(error) = result {
        node.log.line(format_args!("synchronizing project descriptions: {error}"));
    }
}
