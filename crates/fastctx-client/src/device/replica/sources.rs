//! Read the conversation streams kept by their ordering computers. Their
//! locations come from the signed epochs. A permit is scoped to this device
//! and must be checked on the source, even over a direct connection.

use super::{Replica, blocking, pass};
use fastctx_net::{
    asset_peer::{Job, Line, Moving, asked_on},
    link::Link,
    sign::PublicKey,
};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    MachineName,
    access::{HubId, Purpose},
    asset_peers::{Ask, Head, Permit},
    assets::{self as wire, Reply, Request},
    remote::{RemoteCall, RemoteReply},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

type Peer = (HubId, MachineName);
type Revisions = HashMap<(HubId, MachineName, String), Vec<Head>>;
type Known = HashMap<Peer, ([u8; 32], Option<jiff::Timestamp>, bool)>;

#[derive(Default)]
pub(super) struct Sources {
    lines: Mutex<HashMap<Peer, Line>>,
    known: Mutex<Known>,
    missing: Mutex<HashMap<HubId, HashSet<PublicKey>>>,
    heads: Mutex<Revisions>,
    permits: Mutex<HashMap<(HubId, String), (Instant, Permit)>>,
}

impl Sources {
    pub(super) fn begin(&self, hub: &HubId) {
        self.heads.lock().retain(|(id, _, _), _| id != hub);
        self.permits.lock().retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
        self.lines.lock().retain(|_, line| !line.closed());
    }

    // A fresh scan will rediscover any writers that are still offline.
    pub(super) fn scanning(&self, hub: &HubId) {
        self.missing.lock().remove(hub);
    }

    pub(super) fn returned(&self, link: &Link) -> bool {
        let view = link.view();
        self.missing
            .lock()
            .get(link.hub())
            .is_some_and(|keys| view.machines().any(|member| member.online && keys.contains(&member.key)))
    }

    pub(super) fn left(&self, hub: &HubId) {
        self.scanning(hub);
        self.known.lock().retain(|(id, _), _| id != hub);
        self.permits.lock().retain(|(id, _), _| id != hub);
        self.lines.lock().retain(|(id, _), _| id != hub);
        self.heads.lock().retain(|(id, _, _), _| id != hub);
    }

    pub(super) fn supports(&self, hub: &HubId, name: &MachineName) -> bool {
        self.known.lock().get(&(hub.clone(), name.clone())).is_some_and(|(_, _, ok)| *ok)
    }

    async fn available(&self, link: &Arc<Link>, name: &MachineName) -> Result<bool, String> {
        let view = link.view();
        let Some(peer) = view.member(name).filter(|m| m.online) else { return Ok(false) };
        let identity = (view.hub.clone(), name.clone());
        if let Some((key, since, supported)) = self.known.lock().get(&identity)
            && key == peer.key.as_bytes()
            && *since == peer.since
        {
            return Ok(*supported);
        }
        let Some(account) = view
            .me()
            .and_then(|me| me.logins.iter().find(|acct| view.admits(&me.name, acct, name, Purpose::Agents).is_ok()))
        else {
            return Ok(false);
        };
        let answer = link.call(name, account, Purpose::Look, RemoteCall::Facts).await.map_err(|e| e.to_string())?;
        let allowed = matches!(answer,Ok(RemoteReply::Facts(facts)) if facts.device_history);
        self.known.lock().insert(identity, (*peer.key.as_bytes(), peer.since, allowed));
        Ok(allowed)
    }
}

pub(super) struct Source {
    pub machine: MachineName,
    pub key: PublicKey,
    pub permit: Permit,
    pub scope: String,
}

pub(super) fn direct(link: &Link, scope: &str, stream: &str) -> bool {
    link.asset_version() >= wire::DIRECT && wire::of_conversation(scope) && !fastctx_content::v2::hub_orders(stream)
}

impl Source {
    pub(super) async fn find(
        replica: &Replica,
        link: &Arc<Link>,
        scope: &str,
        stream: &str,
    ) -> Result<Option<Self>, String> {
        let (key, name) = (scope.to_owned(), stream.to_owned());
        let Some(orderer) = blocking(&replica.library, move |library| library.orderer(&key, &name)).await? else {
            return Ok(None);
        };
        let key = PublicKey::from_bytes(orderer);
        let Some(machine) = link.view().by_key(&key).map(|m| m.name.clone()) else { return Ok(None) };
        let sources = &replica.sources;
        if !sources.available(link, &machine).await? {
            // Only keep identities, not one pending transfer per conversation.
            if replica.on_demand(link.hub()) && !link.view().by_key(&key).is_some_and(|m| m.online) {
                sources.missing.lock().entry(link.hub().clone()).or_default().insert(key);
            }
            return Ok(None);
        }
        let id = (link.hub().clone(), scope.to_owned());
        let known = sources
            .permits
            .lock()
            .get(&id)
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(60))
            .map(|(_, p)| p.clone());
        let permit = match known {
            Some(p) => p,
            None => {
                let request = Request::Permits { scopes: vec![scope.to_owned()] };
                let Reply::Permits { until, granted, word } = pass::ask(replica, link, request).await? else {
                    return Err("the hub did not grant the replica".into());
                };
                if !granted.iter().any(|s| s == scope) {
                    return Err("the hub did not authorize this replica".into());
                }
                let permit = Permit { until, granted, word };
                sources.permits.lock().insert(id, (Instant::now(), permit.clone()));
                permit
            }
        };
        Ok(Some(Self { machine, key, permit, scope: scope.to_owned() }))
    }

    async fn ask<T>(
        &self,
        replica: &Replica,
        link: &Arc<Link>,
        make: impl Fn(Moving, oneshot::Sender<Result<T, String>>) -> Job,
    ) -> Result<T, String> {
        let name = &self.machine;
        let id = (link.hub().clone(), name.clone());
        let sources = &replica.sources;
        let kept = sources.lines.lock().remove(&id).filter(|l| !l.closed());
        let mut retry = kept.is_some();
        let mut line = match kept {
            Some(l) => l,
            None => Line::open(link, name)?,
        };
        loop {
            let result = asked_on(&line, name, Duration::from_secs(120), &make).await;
            match result {
                Ok(value) => {
                    sources.lines.lock().insert(id, line);
                    return Ok(value);
                }
                Err(_) if retry && line.closed() => {
                    retry = false;
                    line = Line::open(link, name)?;
                }
                Err(why) => {
                    sources.permits.lock().remove(&(link.hub().clone(), self.scope.clone()));
                    return Err(why);
                }
            }
        }
    }

    pub(super) async fn head(&self, replica: &Replica, link: &Arc<Link>, stream: &str) -> Result<Option<Head>, String> {
        let key = (link.hub().clone(), self.machine.clone(), self.scope.clone());
        let find = |h: &Vec<Head>| h.iter().find(|h| h.scope == self.scope && h.stream == stream).cloned();
        if let Some(current) = replica.sources.heads.lock().get(&key) {
            return Ok(find(current));
        }
        let ask = Ask::Heads { permit: self.permit.clone(), scopes: vec![self.scope.clone()] };
        let heads = self.ask(replica, link, |moving, answer| Job::Heads { ask: ask.clone(), moving, answer }).await?;
        let head = find(&heads);
        replica.sources.heads.lock().insert(key, heads);
        Ok(head)
    }

    pub(super) async fn window(&self, replica: &Replica, link: &Arc<Link>, holding: i64) -> Result<u64, String> {
        let ask = Ask::Window { permit: self.permit.clone(), scope: self.scope.clone() };
        let page = self.ask(replica, link, |moving, answer| Job::Window { ask: ask.clone(), moving, answer }).await?;
        let (key, library, scope) = (self.key, replica.library.clone(), self.scope.clone());
        fastctx_platform::task::blocking(move || crate::history_window::install(&library, &scope, holding, key, *page))
            .await
            .map(Option::unwrap_or_default)
    }

    pub(super) async fn frames(
        &self,
        replica: &Replica,
        link: &Arc<Link>,
        stream: &str,
        at: u64,
    ) -> Result<Vec<wire::Frame>, String> {
        let ask = Ask::Frames {
            permit: self.permit.clone(),
            scope: self.scope.clone(),
            stream: stream.to_owned(),
            from: at,
            frames: fastctx_types::asset_lines::FRAMES as u32,
        };
        self.ask(replica, link, |moving, answer| Job::Frames { ask: ask.clone(), moving, answer }).await
    }

    pub(super) async fn object(
        &self,
        replica: &Replica,
        link: &Arc<Link>,
        object: wire::ObjectRef,
    ) -> Result<Option<Vec<u8>>, String> {
        if object.size > fastctx_types::asset_peers::OBJECT_BYTES {
            return Ok(None);
        }
        let wanted = vec![object];
        let ask = Ask::Objects { permit: self.permit.clone(), scope: self.scope.clone(), objects: wanted.clone() };
        let mut objects = self
            .ask(replica, link, |moving, answer| Job::Objects {
                ask: ask.clone(),
                wanted: wanted.clone(),
                moving,
                answer,
            })
            .await?;
        Ok(objects.pop().flatten())
    }
}
