//! Watch activity and private mail. A plan change is only a hint. Local status
//! cursors and the existing remote activity deltas identify the affected
//! conversations. A late consumer rebuilds its index from current state.

use super::{Library, Node, source::Source};
use fastctx_platform::task;
use fastctx_types::{Address, MachineName, ResidentId, account_records::Watched, plan};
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
    pub plan_changed: bool,
}

pub(super) struct Feed {
    local: watch::Receiver<u64>,
    seen: u64,
    remote: broadcast::Receiver<(MachineName, Option<ResidentId>)>,
    plans: BoxStream<'static, Result<Watched, String>>,
    pub sources: BTreeMap<ResidentId, Source>,
    pub mail: super::mail::Mailbox,
    plan_changes: BTreeSet<ResidentId>,
    importing: bool,
    branch: Option<String>,
    pending: VecDeque<ResidentId>,
    queued: BTreeSet<ResidentId>,
    retry: BTreeMap<ResidentId, (Instant, u8)>,
}

pub(super) enum Signal {
    Local,
    Remote(MachineName, Option<ResidentId>),
    Snapshot,
    Plans(Watched),
    Mail(Watched),
    Retry,
}

impl Feed {
    pub async fn open(node: &Arc<Node>, library: &Arc<Library>, importing: bool) -> Result<Self, String> {
        let local = node.residents.changes();
        let remote = library.link.activity_changes();
        let mail = super::mail::Mailbox::open(library).await?;
        let plans = if importing || !library.link.view().conversation_plans {
            stream::pending().boxed()
        } else {
            let watch = library.link.watch_account_records(library.account().account.clone(), plan::KIND.into())?;
            stream::unfold(watch, |mut watch| async move {
                let page = watch.next().await;
                Some((page, watch))
            })
            .boxed()
        };
        let mut feed = Self {
            local,
            remote,
            plans,
            seen: 0,
            sources: BTreeMap::new(),
            mail,
            plan_changes: BTreeSet::new(),
            importing,
            branch: None,
            pending: VecDeque::new(),
            queued: BTreeSet::new(),
            retry: BTreeMap::new(),
        };
        feed.update(node, library, Signal::Local).await;
        feed.update(node, library, Signal::Snapshot).await;
        Ok(feed)
    }

    pub fn branch(&self, scope: &str) -> (Self, watch::Sender<()>) {
        let (mail, notify) = self.mail.branch(scope);
        (
            Self {
                local: self.local.clone(),
                remote: self.remote.resubscribe(),
                plans: stream::pending().boxed(),
                sources: self.sources.clone(),
                seen: self.seen,
                mail,
                branch: Some(scope.to_owned()),
                importing: false,
                plan_changes: BTreeSet::new(),
                pending: VecDeque::new(),
                queued: BTreeSet::new(),
                retry: BTreeMap::new(),
            },
            notify,
        )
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
            result=self.mail.signal()=>result.map(Signal::Mail),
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
        if self.importing {
            return;
        }
        let Some(source) = self.sources.get(id) else { return };
        if !library.assigned(source.key()) {
            return;
        }
        let since = source.entered.max(library.settings.since);
        let input = source.input.as_ref().is_some_and(|v| v.1 >= since);
        let ended = source.ended.as_ref().is_some_and(|v| v.1 >= since);
        if input || (ended && source.input.is_some()) {
            self.retry.remove(id);
            self.queue(id.clone());
        }
    }

    fn observe(&mut self, library: &Library, id: ResidentId, source: Option<Source>) {
        let Some(source) = source.filter(|s| !s.private_chat) else {
            self.sources.remove(&id);
            self.retry.remove(&id);
            return;
        };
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
            .is_some_and(|member| member.online && fastctx_net::storage::owned(member, &library.account().account))
        {
            self.replace(library, machine, Vec::new());
            return;
        }
        let current = library
            .link
            .activity_on(machine)
            .into_iter()
            .filter_map(|r| Source::remote(library, machine, &r))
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
                let updates = task::blocking(move || {
                    let ids = if full { reader.residents.ids().into_iter().collect() } else { changes.residents };
                    ids.into_iter()
                        .map(|id| {
                            let source = Source::here(&reader, &scope, &id);
                            (id, source)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
                if full {
                    let sources = updates.into_iter().filter_map(|(_, s)| s).collect();
                    self.replace(library, &library.link.view().me, sources);
                } else {
                    for (id, s) in updates {
                        self.observe(library, id, s)
                    }
                }
            }
            Signal::Snapshot => {
                let view = library.link.view();
                self.sources.retain(|_, s| view.is_me(&s.address.machine));
                for m in
                    view.machines().filter(|m| m.online && fastctx_net::storage::owned(m, &library.account().account))
                {
                    self.remote(library, &m.name);
                }
            }
            Signal::Remote(machine, None) => self.remote(library, &machine),
            Signal::Remote(machine, Some(id)) => {
                let view = library.link.view();
                if view.is_me(&machine)
                    || view
                        .member(&machine)
                        .is_none_or(|member| !fastctx_net::storage::owned(member, &library.account().account))
                {
                    return;
                }
                let row = library.link.activity_of(&Address { machine: machine.clone(), resident: id.clone() });
                let found = row.as_ref().and_then(|r| Source::remote(library, &machine, r));
                if found.is_some() || self.sources.get(&id).is_some_and(|s| s.address.machine == machine) {
                    self.observe(library, id, found);
                }
            }
            Signal::Mail(update) => {
                if let Some(scope) = &self.branch {
                    self.mail.retry(scope);
                } else {
                    self.mail.changed(update);
                }
            }
            Signal::Plans(Watched::Changed { metadata }) => {
                if let Ok(id) = metadata.key.parse::<ResidentId>() {
                    if metadata.deleted {
                        self.plan_changes.remove(&id);
                    } else if self.sources.contains_key(&id) {
                        self.plan_changes.insert(id);
                    }
                }
            }
            Signal::Plans(_) => {}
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
        self.matching(|key| scope.is_none_or(|name| key == name))
    }
    pub fn matching(&mut self, accept: impl Fn(&str) -> bool) -> Option<Candidate> {
        for _ in 0..self.pending.len() {
            let id = self.pending.pop_front()?;
            self.queued.remove(&id);
            let Some(source) = self.sources.get(&id) else {
                self.retry.remove(&id);
                continue;
            };
            if !accept(source.key()) {
                self.queue(id);
                continue;
            }
            return Some(Candidate { source: source.clone(), plan_changed: self.plan_changes.remove(&id) });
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
