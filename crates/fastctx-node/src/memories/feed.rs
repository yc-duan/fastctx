//! Watch presence and one plan listing on the runner. Node-local status
//! cursors and the existing remote activity deltas identify the affected
//! conversations. A late consumer rebuilds its index from current state.

use super::{Library, Node, source::Source};
use fastctx_platform::task;
use fastctx_types::{
    Address, MachineName, ResidentId,
    account_records::{Metadata, Watched},
    plan,
};
use futures_util::{
    StreamExt,
    stream::{self, BoxStream},
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{broadcast, watch},
    time::Instant,
};

#[derive(Clone)]
pub(super) struct Candidate {
    pub source: Source,
    pub plan: Option<Metadata>,
}

pub(super) struct Feed {
    local: watch::Receiver<u64>,
    seen: u64,
    remote: broadcast::Receiver<(MachineName, Option<ResidentId>)>,
    plans: BoxStream<'static, Result<Watched, String>>,
    pub sources: BTreeMap<ResidentId, Source>,
    pub versions: BTreeMap<ResidentId, Metadata>,
    pub arrivals: Option<super::import::Arrivals>,
    pending: VecDeque<ResidentId>,
    queued: BTreeSet<ResidentId>,
    retry: BTreeMap<ResidentId, (Instant, u8)>,
}

pub(super) enum Signal {
    Local,
    Remote(MachineName, Option<ResidentId>),
    Snapshot,
    Plans(Watched),
    Retry,
}

impl Feed {
    pub async fn open(node: &Arc<Node>, library: &Arc<Library>, importing: bool) -> Result<Self, String> {
        let local = node.residents.changes();
        let remote = library.link.activity_changes();
        let mut watch = library.link.watch_account_records(library.account().account.clone(), plan::KIND.into())?;
        let first = watch.next().await?;
        // Preserve an in-flight reload if a presence notification wins the
        // select. Dropping the feed also drops the listing subscription.
        let plans = stream::unfold(watch, |mut watch| async move {
            let page = watch.next().await;
            Some((page, watch))
        })
        .boxed();
        let mut feed = Self {
            local,
            remote,
            plans,
            seen: 0,
            sources: BTreeMap::new(),
            versions: BTreeMap::new(),
            arrivals: importing.then(Default::default),
            pending: VecDeque::new(),
            queued: BTreeSet::new(),
            retry: BTreeMap::new(),
        };
        feed.plans(first, library);
        feed.update(node, library, Signal::Local).await;
        feed.update(node, library, Signal::Snapshot).await;
        Ok(feed)
    }

    pub async fn signal(&mut self) -> Result<Signal, String> {
        let next = self.retry.iter().filter(|(id, _)| !self.queued.contains(*id)).map(|(_, v)| v.0).min();
        tokio::select! {
            result=self.local.changed()=> result.map(|_|Signal::Local).map_err(|_|"local activity ended".into()),
            result=self.remote.recv()=> match result{
                Ok((machine,id))=>Ok(Signal::Remote(machine,id)),
                Err(broadcast::error::RecvError::Lagged(_))=>Ok(Signal::Snapshot),
                Err(_)=>Err("remote activity ended".into())
            },
            result=self.plans.next()=>Ok(Signal::Plans(result.ok_or("plan listing closed")??)),
            ()=async{if let Some(at)=next{tokio::time::sleep_until(at).await}else{std::future::pending::<()>().await}}=>Ok(Signal::Retry)
        }
    }

    fn queue(&mut self, id: ResidentId) {
        if self.queued.insert(id.clone()) {
            self.pending.push_back(id)
        }
    }

    fn touched(&mut self, id: &ResidentId, library: &Library) {
        // A fresh feed will replay activity from the migration boundary.
        if self.arrivals.is_some() {
            return;
        }
        let Some(source) = self.sources.get(id) else { return };
        let since = source.entered.max(library.settings.since);
        let input = source.input.as_ref().is_some_and(|v| v.1 >= since);
        let ended = source.ended.as_ref().is_some_and(|v| v.1 >= since);
        let plan = self.versions.get(id).is_some_and(|m| m.at >= since);
        if input || plan || (ended && source.input.is_some()) {
            self.retry.remove(id);
            self.queue(id.clone());
        }
    }

    fn plans(&mut self, update: Watched, library: &Library) {
        match update {
            Watched::Current { entries } => {
                self.versions = entries.into_iter().filter_map(|m| Some((m.key.parse().ok()?, m))).collect();
                for id in self.versions.keys().cloned().collect::<Vec<_>>() {
                    self.plan_changed(id, library)
                }
            }
            Watched::Changed { metadata } => {
                let Ok(id) = metadata.key.parse::<ResidentId>() else { return };
                if self.versions.get(&id).is_some_and(|m| m.version >= metadata.version) {
                    return;
                }
                self.versions.insert(id.clone(), metadata);
                self.plan_changed(id, library);
            }
            Watched::Reload => {}
        }
    }

    fn plan_changed(&mut self, id: ResidentId, library: &Library) {
        if let Some(waiting) = &mut self.arrivals {
            waiting.changed(&id);
        }
        self.touched(&id, library);
    }

    fn observe(&mut self, library: &Library, id: ResidentId, source: Option<Source>) {
        let Some(source) = source else {
            self.sources.remove(&id);
            self.retry.remove(&id);
            return;
        };
        if let Some(waiting) = &mut self.arrivals {
            waiting.available(&id);
        }
        if self.sources.get(&id) == Some(&source) {
            return;
        }
        self.sources.insert(id.clone(), source);
        self.touched(&id, library);
    }

    fn replace(&mut self, library: &Library, machine: &MachineName, new: Vec<Source>) {
        let present = new.iter().map(|s| &s.address.resident).collect::<BTreeSet<_>>();
        self.sources.retain(|id, s| s.address.machine != *machine || present.contains(id));
        for s in new {
            self.observe(library, s.address.resident.clone(), Some(s))
        }
    }

    fn remote(&mut self, library: &Library, machine: &MachineName) {
        let view = library.link.view();
        if view.is_me(machine) {
            return;
        }
        if !view
            .member(machine)
            .is_some_and(|member| member.online && member.home.as_ref() == Some(&library.account().account))
        {
            self.replace(library, machine, Vec::new());
            return;
        }
        let current = library
            .link
            .activity_on(machine)
            .into_iter()
            .filter_map(|r| {
                let source = Source::remote(library, machine, &r);
                if source.is_none()
                    && let Some(waiting) = &mut self.arrivals
                    && library.link.view().member(machine).is_some_and(|m| m.online)
                {
                    waiting.excluded(&r.about.id);
                }
                source
            })
            .collect();
        self.replace(library, machine, current);
    }

    pub async fn update(&mut self, node: &Arc<Node>, library: &Arc<Library>, signal: Signal) {
        match signal {
            Signal::Local => {
                self.local.borrow_and_update();
                let changes = node.residents.changed_since(self.seen);
                self.seen = changes.at;
                let (reader, scope) = (node.clone(), library.clone());
                let full = changes.everyone;
                let importing = self.arrivals.is_some();
                let updates = task::blocking(move || {
                    let ids = if full { reader.residents.ids().into_iter().collect() } else { changes.residents };
                    ids.into_iter()
                        .map(|id| {
                            let source = Source::here(&reader, &scope, &id);
                            let known =
                                importing && source.is_none() && (full || reader.residents.on_record(&id).is_some());
                            (id, source, known)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
                if let Some(waiting) = &mut self.arrivals {
                    for (id, _, excluded) in &updates {
                        if *excluded {
                            waiting.excluded(id);
                        }
                    }
                }
                if full {
                    let sources = updates.into_iter().filter_map(|(_, s, _)| s).collect();
                    self.replace(library, &library.link.view().me, sources);
                } else {
                    for (id, s, _) in updates {
                        self.observe(library, id, s)
                    }
                }
            }
            Signal::Snapshot => {
                let view = library.link.view();
                self.sources.retain(|_, s| view.is_me(&s.address.machine));
                for m in view.machines().filter(|m| m.online && m.home.as_ref() == Some(&library.account().account)) {
                    self.remote(library, &m.name);
                }
            }
            Signal::Remote(machine, None) => self.remote(library, &machine),
            Signal::Remote(machine, Some(id)) => {
                if library.link.view().is_me(&machine) {
                    return;
                }
                let row = library.link.activity_of(&Address { machine: machine.clone(), resident: id.clone() });
                let found = row.as_ref().and_then(|r| Source::remote(library, &machine, r));
                if row.is_some()
                    && found.is_none()
                    && let Some(waiting) = &mut self.arrivals
                    && library.link.view().member(&machine).is_some_and(|m| m.online)
                {
                    waiting.excluded(&id);
                }
                if found.is_some() || self.sources.get(&id).is_some_and(|s| s.address.machine == machine) {
                    self.observe(library, id, found);
                }
            }
            Signal::Plans(update) => self.plans(update, library),
            Signal::Retry => {
                let now = Instant::now();
                let due = self.retry.iter().filter(|(_, v)| v.0 <= now).map(|(k, _)| k.clone()).collect::<Vec<_>>();
                for id in due {
                    self.queue(id)
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        self.queued.len() + self.retry.keys().filter(|id| !self.queued.contains(*id)).count()
    }

    pub fn next(&mut self, scope: Option<&str>) -> Option<Candidate> {
        for _ in 0..self.pending.len() {
            let id = self.pending.pop_front()?;
            self.queued.remove(&id);
            let Some(source) = self.sources.get(&id) else {
                self.retry.remove(&id);
                continue;
            };
            if scope.is_some_and(|key| key != source.key()) {
                self.queue(id);
                continue;
            }
            return Some(Candidate { source: source.clone(), plan: self.versions.get(&id).cloned() });
        }
        None
    }

    pub fn done(&mut self, source: &Source, more: bool) {
        self.retry.remove(&source.address.resident);
        self.committed(source, more);
    }

    pub fn committed(&mut self, source: &Source, more: bool) {
        if more {
            self.queue(source.address.resident.clone());
        }
    }

    pub fn defer(&mut self, source: &Source) {
        let id = &source.address.resident;
        if self.sources.get(id) != Some(source) {
            return;
        }
        let n = self.retry.get(id).map_or(0, |v| v.1.saturating_add(1));
        let delay = if n < 6 { Duration::from_millis(140 << n) } else { Duration::from_secs(60) };
        self.retry.insert(id.clone(), (Instant::now() + delay, n));
    }

    pub fn renew(&mut self, id: ResidentId) {
        self.retry.remove(&id);
        self.queue(id)
    }
}
