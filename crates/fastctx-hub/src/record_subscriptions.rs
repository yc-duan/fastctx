//! Selective metadata hints for each connected computer.

mod index;

use crate::Hub;
use fastctx_net::sign::PublicKey;
use fastctx_types::{AccountName, MachineName, account_records::Metadata};
use index::{BUDGET, Interest, Selection};

pub(crate) struct Records {
    plans: Option<Selection>,
    briefs: Option<Selection>,
    placements: Option<Selection>,
    skills: Option<Selection>,
}

impl Default for Records {
    fn default() -> Self {
        Self {
            plans: Some(Selection::new(&BUDGET)),
            briefs: Some(Selection::new(&BUDGET)),
            placements: Some(Selection::new(&BUDGET)),
            skills: Some(Selection::new(&BUDGET)),
        }
    }
}

impl Records {
    pub(crate) fn wants(&self, account: &AccountName, metadata: &Metadata) -> bool {
        // A change to a plan invalidates its displayed summary immediately,
        // even if the authoring machine went offline before it could run.
        if metadata.kind == fastctx_types::plan::KIND
            && self.briefs.as_ref().is_none_or(|index| index.wants(account, &metadata.key))
        {
            return true;
        }
        let stream = match metadata.kind.as_str() {
            fastctx_types::plan::KIND => &self.plans,
            fastctx_types::background::BRIEF => &self.briefs,
            fastctx_types::placement::KIND => &self.placements,
            fastctx_types::skills::KIND => &self.skills,
            _ => return true,
        };
        stream.as_ref().is_none_or(|index| index.wants(account, &metadata.key))
    }

    fn set(&mut self, account: &AccountName, kind: &str, interest: Interest<'_>, following: bool) -> Option<Selection> {
        let stream = match kind {
            fastctx_types::plan::KIND => &mut self.plans,
            fastctx_types::background::BRIEF => &mut self.briefs,
            fastctx_types::placement::KIND => &mut self.placements,
            fastctx_types::skills::KIND => &mut self.skills,
            _ => return None,
        };
        let kept = stream.as_mut()?.set(account, interest, following);
        if kept { None } else { stream.take() }
    }
}

fn select<'a>(
    hub: &Hub,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
    kind: &str,
    interests: impl IntoIterator<Item = Interest<'a>>,
    following: bool,
) -> Result<(), String> {
    if !fastctx_types::account_records::selective(kind) {
        return Ok(());
    }
    let retired = {
        let mut sessions = hub.sessions();
        let session =
            sessions.get_mut(from).filter(|session| session.key == *key).ok_or("the record reader disconnected")?;
        session.record_keys.as_mut().and_then(|records| {
            interests.into_iter().find_map(|interest| records.set(account, kind, interest, following))
        })
    };
    // Reclaim a large index outside the session directory lock.
    if retired.is_some() {
        drop(retired);
        fastctx_platform::readings::counter_of("hub.record_feed", kind).add(1);
    }
    Ok(())
}

/// Register one bounded slice of the same account's plans while their
/// metadata is locked, so no change can fall between reading and following.
pub(crate) fn plans<'a>(
    hub: &Hub,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
    names: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    select(hub, from, key, account, fastctx_types::plan::KIND, names.map(Interest::Key), true)
}

pub(crate) fn follow(
    hub: &Hub,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
    kind: &str,
    name: &str,
) -> Result<(), String> {
    select(hub, from, key, account, kind, [Interest::Key(name)], true)
}

pub(crate) fn deleted(hub: &Hub, from: &MachineName, key: &PublicKey, account: &AccountName, kind: &str, name: &str) {
    let _ = select(hub, from, key, account, kind, [Interest::Key(name)], false);
}

pub(crate) fn folder_reader(hub: &Hub, from: &MachineName, key: &PublicKey) -> bool {
    hub.sessions().get(from).is_some_and(|session| session.key == *key && session.skill_files)
}

/// Listing watches are independent of both working copies and other readers.
pub(crate) fn watch(
    hub: &Hub,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
    kind: &str,
    (id, owner): (&str, Option<&fastctx_types::ResidentId>),
    following: bool,
) -> Result<(), String> {
    id.parse::<fastctx_types::NoticeId>().map_err(|error| error.to_string())?;
    let interest = match owner {
        Some(owner) if kind == fastctx_types::background::BRIEF => Interest::Document(owner.as_str(), id),
        Some(_) => return Err("only a plan card accepts a scoped watch".into()),
        None => Interest::List(id),
    };
    select(hub, from, key, account, kind, [interest], following)
}

/// Only declared readers receive new shared-record shapes and notifications.
pub(crate) fn replica_reader(hub: &Hub, from: &MachineName, key: &PublicKey) -> bool {
    hub.sessions().get(from).is_some_and(|session| session.key == *key && session.replicated_records)
}
