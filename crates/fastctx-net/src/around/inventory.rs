//! Shared inventory reads for computers and mobile clients. Each authorized
//! machine/account pair has one flight. The visible list never waits for
//! the last machine to answer.

mod scope;
mod slot;

use super::{Asked, Heard, Reachable, answers};
use crate::{directory::Member, link::Link, sign::PublicKey};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    AccountName, MachineName,
    access::{HubId, Written},
    agents::MachineAgents,
    logins::MachineLoginsHeard,
    observation::{MachineSource, Observation},
    remote::{RemoteCall, RemoteReply},
};
use jiff::Timestamp;
use scope::{Directory, Scope};
use slot::Slot;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::time::{Instant, timeout_at};

// A short first frame absorbs nearby replies. All lookups share its deadline.
const FIRST: Duration = Duration::from_millis(75);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Agents,
    Logins,
}

impl Kind {
    fn call(self) -> RemoteCall {
        match self {
            Self::Agents => RemoteCall::Agents,
            Self::Logins => RemoteCall::AgentLogins,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// The UI subscribes to changes and can label last-known values.
    AtOnce,
    /// Return valid answers and wait for the others.
    Waited,
    /// Read an individual machine now, including after a command.
    Fresh,
}

impl Reading {
    pub fn of(machine: Option<&Written>, at_once: bool) -> Self {
        if machine.is_some() {
            Self::Fresh
        } else if at_once {
            Self::AtOnce
        } else {
            Self::Waited
        }
    }
}

#[derive(Clone, Eq, PartialEq, Hash)]
struct Key {
    kind: Kind,
    hub: HubId,
    machine: PublicKey,
    account: AccountName,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Presence {
    online: bool,
    since: Option<Timestamp>,
    number: Option<u64>,
}

impl Presence {
    fn of(member: &Member) -> Self {
        Self { online: member.online, since: member.since, number: member.numbers.and_then(|n| n.logins) }
    }
}

struct Inner {
    slots: Mutex<HashMap<Key, Arc<Slot>>>,
    turns: Arc<tokio::sync::Semaphore>,
    changed: Box<dyn Fn() + Send + Sync>,
    within: Duration,
}

pub struct Inventory {
    inner: Arc<Inner>,
}

impl Inventory {
    pub fn new(within: Duration, changed: impl Fn() + Send + Sync + 'static) -> Self {
        let inner = Inner {
            slots: Mutex::default(),
            turns: Arc::new(tokio::sync::Semaphore::new(32)),
            changed: Box::new(changed),
            within,
        };
        Self { inner: Arc::new(inner) }
    }

    pub fn forget(&self, hub: &HubId) {
        self.inner.slots.lock().retain(|key, _| key.hub != *hub);
        (self.inner.changed)();
    }

    /// A reply issued before a local edit must never supersede it.
    pub fn edited(&self, link: &Link, machine: &MachineName) {
        if let Some(member) = link.view().member(machine) {
            self.inner.slots.lock().retain(|key, _| &key.hub != link.hub() || key.machine != member.key);
            (self.inner.changed)();
        }
    }

    /// A presence update cannot change access. A directory edit can add
    /// new destinations, and retires only the entries it invalidates.
    pub fn observe(&self, link: &Link, directory: bool) {
        if !directory && self.inner.slots.lock().is_empty() {
            return;
        }
        let mut changed = directory;
        if directory {
            let now = Directory::of(link);
            self.inner.slots.lock().retain(|key, slot| {
                if &key.hub != link.hub() {
                    return true;
                }
                let Some((scope, presence)) = now.as_ref().and_then(|now| now.get(key)) else { return false };
                slot.observe(presence);
                slot.scope == scope
            });
        } else {
            let view = link.view();
            let machines: HashMap<_, _> =
                view.machines().filter(|m| !m.managed).map(|m| (m.key, Presence::of(m))).collect();
            for (key, slot) in self.inner.slots.lock().iter() {
                if &key.hub == link.hub()
                    && let Some(&presence) = machines.get(&key.machine)
                {
                    changed |= slot.observe(presence);
                }
            }
        }
        if changed {
            (self.inner.changed)();
        }
    }

    /// An assistance for the default login does not name a directory.
    /// Use only this reader's last confirmed projection of this machine
    /// while its identity and grants still match. Never start a lookup.
    pub fn was_default(
        &self,
        link: &Link,
        machine: PublicKey,
        account: &AccountName,
        agent: &str,
        dir: &std::path::Path,
    ) -> bool {
        let key = Key { kind: Kind::Logins, hub: link.hub().clone(), machine, account: account.clone() };
        let Some((scope, presence)) = Directory::of(link).and_then(|directory| directory.get(&key)) else {
            return false;
        };
        let slot = self.inner.slots.lock().get(&key).cloned();
        let Some(slot) = slot.filter(|slot| slot.scope == scope) else { return false };
        let answer = slot.get(Reading::AtOnce, presence);
        matches!(answer.value.as_deref(), Some(Heard::Answered(RemoteReply::AgentLogins(logins)))
            if logins.of(agent).is_some_and(|side| side.listed.iter().any(|login| login.default && login.dir == dir)))
    }

    pub async fn agents(&self, targets: Vec<Reachable>, mode: Reading) -> Vec<MachineAgents> {
        self.read(Kind::Agents, targets, mode, answers::Answers::agents, |machine, observation| MachineAgents::Asking {
            machine,
            observation: Some(observation),
        })
        .await
    }

    pub async fn logins(&self, targets: Vec<Reachable>, mode: Reading) -> Vec<MachineLoginsHeard> {
        self.read(Kind::Logins, targets, mode, answers::Answers::logins, |machine, observation| {
            MachineLoginsHeard::Asking { machine, observation: Some(observation) }
        })
        .await
    }

    async fn read<T>(
        &self,
        kind: Kind,
        targets: Vec<Reachable>,
        mode: Reading,
        told: impl Fn(answers::Answers) -> T,
        loading: impl Fn(MachineName, Observation) -> T,
    ) -> Vec<T> {
        let until = Instant::now() + if mode == Reading::AtOnce { FIRST } else { self.inner.within };
        let mut pending = Vec::new();
        let mut heard = Vec::new();
        for target in targets {
            let key =
                Key { kind, hub: target.link.hub().clone(), machine: target.key, account: target.account.clone() };
            let mut asked = Asked {
                source: MachineSource {
                    hub: key.hub.clone(),
                    key: key.machine.to_string(),
                    written: target.written.clone(),
                },
                account: target.account.clone(),
            };
            let Some((scope, presence)) = Directory::of(&target.link).and_then(|d| d.get(&key)) else {
                heard.push((asked, withdrawn()));
                continue;
            };
            if scope.managed && mode != Reading::Fresh {
                continue;
            }
            asked.source.written.name = scope.name.clone();
            let slot = {
                let mut slots = self.inner.slots.lock();
                if let Some(slot) = slots.get(&key).filter(|slot| slot.scope == scope) {
                    slot.observe(presence);
                    slot.clone()
                } else {
                    let slot = Arc::new(Slot::new(scope, presence));
                    slots.insert(key.clone(), slot.clone());
                    slot
                }
            };
            let wait = slot.start(self, &key, &target, mode);
            pending.push((key, target.link, slot, asked, wait));
        }
        // Start every lookup before waiting. After the await, check all
        // projections together, including those that were warm at entry.
        for (_, _, _, _, wait) in &mut pending {
            if let Some(wait) = wait
                && timeout_at(until, wait.changed()).await.is_err()
            {
                break;
            }
        }
        let mut retained = HashMap::<_, Timestamp>::new();
        let mut waiting = Vec::new();
        for (key, link, slot, asked, _) in pending {
            let current = Directory::of(&link).and_then(|d| d.get(&key));
            let Some((_, presence)) = current.filter(|(scope, _)| *scope == slot.scope) else {
                heard.push((asked, withdrawn()));
                continue;
            };
            if !self.inner.slots.lock().get(&key).is_some_and(|entry| Arc::ptr_eq(entry, &slot)) {
                if mode == Reading::AtOnce {
                    waiting.push(asked);
                } else {
                    heard.push((asked, withdrawn()));
                }
                continue;
            }
            let result = slot.get(mode, presence);
            if result.value.is_none() && result.problem.is_none() {
                waiting.push(asked);
                continue;
            }
            if let Some(at) = result.retained_at {
                retained
                    .entry((key.hub, asked.source.key.clone()))
                    .and_modify(|old| *old = (*old).min(at))
                    .or_insert(at);
            }
            if let Some(answer) = result.value {
                heard.push((asked.clone(), (*answer).clone()));
            }
            if let Some(reason) = result.problem {
                heard.push((asked, reason));
            }
        }
        let mut listed = Vec::new();
        let mut present = HashSet::new();
        for mut group in answers::collect(heard) {
            let key = (group.source.hub.clone(), group.source.key.clone());
            group.retained_at = retained.remove(&key);
            present.insert(key);
            listed.push((group.source.written.clone(), told(group)));
        }
        for asked in waiting {
            if present.insert((asked.source.hub.clone(), asked.source.key.clone())) {
                let written = asked.source.written.clone();
                let observation = Observation { source: asked.source, unanswered: Vec::new(), retained_at: None };
                listed.push((written.clone(), loading(written.name, observation)));
            }
        }
        listed.sort_by(|a, b| a.0.cmp(&b.0));
        listed.into_iter().map(|(_, entry)| entry).collect()
    }
}

fn withdrawn() -> Heard {
    Heard::NoAnswer("the inventory changed while it was being read".into())
}
