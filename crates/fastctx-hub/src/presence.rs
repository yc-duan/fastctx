//! Reverse account indexes and coalesced presence fanout. The work for one
//! member visits only potential readers, then applies the unchanged policy.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use fastctx_net::directory_index::Indexed;
use fastctx_net::wire::Down;
use fastctx_types::numbers::Numbers;
use fastctx_types::{AccountName, MachineName};

use crate::{Hub, Out, views};

#[derive(Default)]
pub(crate) struct Audience {
    acting: HashMap<AccountName, Vec<MachineName>>,
    using: HashMap<AccountName, Vec<MachineName>>,
    whole: Vec<MachineName>,
}

impl Audience {
    pub(crate) fn new(index: &Indexed<'_>) -> Self {
        let mut audience = Self::default();
        for member in &index.all.members {
            if index
                .acts_for(&member.name)
                .iter()
                .any(|account| index.logged_in(&member.name, account) && index.is_super(account))
            {
                audience.whole.push(member.name.clone());
            }
            for account in index.acts_for(&member.name) {
                audience.acting.entry(account).or_default().push(member.name.clone());
            }
            for account in crate::views::users_in(index, &member.name) {
                audience.using.entry(account).or_default().push(member.name.clone());
            }
        }
        audience
    }

    fn number_readers(&self, index: &Indexed<'_>, machine: &MachineName) -> BTreeSet<MachineName> {
        crate::views::users_in(index, machine)
            .iter()
            .flat_map(|account| self.acting.get(account).into_iter().flatten())
            .cloned()
            .collect()
    }

    pub(crate) fn readers(&self, index: &Indexed<'_>, machine: &MachineName) -> BTreeSet<MachineName> {
        self.readers_of(index, std::iter::once(machine))
    }

    /// Several machines can report at once after reconnecting. Expand each
    /// account's audience once, even when it uses every reporting machine.
    pub(super) fn readers_of<'a>(
        &self,
        index: &Indexed<'_>,
        machines: impl IntoIterator<Item = &'a MachineName>,
    ) -> BTreeSet<MachineName> {
        let mut users = BTreeSet::new();
        let mut actors = BTreeSet::new();
        for machine in machines {
            users.extend(crate::views::users_in(index, machine));
            actors.extend(index.acts_for(machine));
        }
        users
            .iter()
            .flat_map(|account| self.acting.get(account).into_iter().flatten())
            .chain(actors.iter().flat_map(|account| self.using.get(account).into_iter().flatten()))
            .chain(&self.whole)
            .cloned()
            .collect()
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Change {
    rev: u64,
    full: bool,
    logins: bool,
    other: bool,
}

impl Hub {
    pub(super) fn present(&self, name: &MachineName) {
        self.queue_presence(name, Change { full: true, ..Change::default() });
    }

    pub(super) fn present_numbers(&self, name: &MachineName, before: Numbers, now: Numbers) {
        let logins = before.logins != now.logins;
        let other = Numbers { logins: None, ..before } != Numbers { logins: None, ..now };
        self.queue_presence(name, Change { logins, other, ..Change::default() });
    }

    fn queue_presence(&self, name: &MachineName, change: Change) {
        let _timing = self.health.presence_queue.time();
        {
            let mut pending = self.pending_presence.lock();
            let pending = pending.entry(name.clone()).or_default();
            pending.rev = self.presence.fetch_add(1, Ordering::SeqCst) + 1;
            pending.full |= change.full;
            pending.logins |= change.logins;
            pending.other |= change.other;
        }
        self.presence_pending.notify_one();
    }

    fn publish_presence(&self, name: &MachineName, change: Change) {
        let _timing = self.health.presence.time();
        let store = self.store();
        let indexed = store.indexed();
        let Some(source) = indexed.member(name) else { return };
        let (readers, numbers) = if change.full {
            (store.audience.readers(&indexed, name), None)
        } else {
            let numbers = self
                .sessions()
                .get(name)
                .filter(|session| session.key == source.key)
                .and_then(|session| session.numbers);
            let Some(numbers) = numbers else { return };
            (store.audience.number_readers(&indexed, name), Some(numbers))
        };
        let rev = change.rev;
        let mut readers = readers.into_iter().filter(|reader| reader != name);
        loop {
            let batch: Vec<_> = readers
                .by_ref()
                .take(64)
                .filter_map(|reader| {
                    let key = indexed.member(&reader)?.key;
                    Some((reader, key))
                })
                .collect();
            if batch.is_empty() {
                break;
            }
            let targets: Vec<_> = {
                let sessions = self.sessions();
                batch
                    .into_iter()
                    .filter_map(|(reader, key)| {
                        let session = sessions.get(&reader).filter(|session| session.key == key)?;
                        Some((reader, session.out.clone(), session.presence, session.number_updates))
                    })
                    .collect()
            };
            for (reader, out, reads, number_updates) in targets {
                if !reads {
                    if change.full {
                        self.presence_changed.notify_one();
                    }
                    continue;
                }
                if let Some(told) = numbers {
                    let rights = views::number_rights(&indexed, &reader, source);
                    if !(rights.agents && change.logins || rights.hands && change.other) {
                        continue;
                    }
                    if number_updates {
                        let numbers = views::visible_numbers(rights, told);
                        let _ = out.send(Out::Frame(Down::Numbers { machine: name.clone(), numbers, rev }));
                        continue;
                    }
                }
                if let Some(presence) = views::presence_for(&store, &indexed, self, &reader, name) {
                    let _ = out.send(Out::Frame(Down::Presence { machine: name.clone(), presence, rev }));
                }
            }
        }
    }
}

pub(crate) async fn run(hub: Weak<crate::Hub>, changed: Arc<tokio::sync::Notify>) {
    loop {
        changed.notified().await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Some(hub) = hub.upgrade() else { return };
        let _ = fastctx_platform::task::spawn_blocking(move || {
            let names = std::mem::take(&mut *hub.pending_presence.lock());
            let mut came_or_went = false;
            for (name, change) in names {
                hub.publish_presence(&name, change);
                came_or_went |= change.full;
            }
            // What follows machines coming and going is not worked through
            // for numbers that moved alone.
            if came_or_went {
                hub.machine_log_changed.notify_one();
                hub.assists_changed.notify_one();
                crate::moving::follow::settle(&hub);
                crate::forget::prune(&hub);
            }
        })
        .await;
    }
}
