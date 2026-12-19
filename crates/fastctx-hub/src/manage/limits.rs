//! A quota edit can keep both the authorization graph and the audience
//! unchanged. Compare the committed row under the same directory writer.

use crate::{Hub, origin::Origin};
use fastctx_net::wire::AssistEdit;
use fastctx_net::{
    directory::{Assist, Directory},
    wire::Change,
};
use fastctx_types::machine_log::{Action, Actor, Outcome};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The editor saw these exact grants. Re-reading the directory before
/// sending cannot establish this invariant at the point of the write.
pub(super) fn check(directory: &Directory, change: &Change) -> Result<bool, String> {
    let Change::Assist {
        machine,
        to,
        agent,
        home,
        assisting,
        until,
        weekly,
        daily,
        share,
        manages,
        direct,
        purge,
        replaces,
        edit: Some(edit),
        ..
    } = change
    else {
        return Ok(false);
    };
    let all = matches!(edit, AssistEdit::Limits(_));
    let shown = match edit {
        AssistEdit::One(shown) | AssistEdit::Limits(shown) => shown,
    };
    if shown.is_empty() || !assisting || !purge.is_empty() || !replaces.is_empty() || (all && direct.is_some()) {
        return Err("a grant edit cannot add, remove or replace an assistance".into());
    }
    let machine = directory.canonical(machine);
    let mut first = false;
    let rows = directory.assists.iter().filter(|row| row.machine == *machine && row.is(agent, home.as_deref()));
    let mut grants = BTreeSet::new();
    for row in rows {
        if row.account == *to {
            first = true;
            if all
                && (row.until, row.weekly, row.daily, row.share, row.manages)
                    != (*until, *weekly, *daily, *share, *manages)
            {
                return Err("the assistance changed before the common limits were saved".into());
            }
        } else if !all {
            continue;
        }
        grants.extend(row.grants());
    }
    if !first || grants.len() != shown.len() || grants != shown.iter().collect() {
        return Err("the assistance has changed; read the login again before editing it".into());
    }
    Ok(all)
}

/// One audit record per recipient in the same commit. The caller writes
/// the first row and saves the book, retaining the existing log format.
pub(super) fn log_others(
    store: &mut crate::store::Store,
    before: &Directory,
    actor: &Actor,
    action: &Action,
) -> Result<(), String> {
    let Action::Assist { machine, to, agent, home, .. } = action else {
        return Err("expected an assistance edit".into());
    };
    let book = &mut *store.book;
    let machine = book.directory.canonical(machine);
    let rows = book
        .directory
        .assists
        .iter()
        .filter(|row| row.machine == *machine && row.account != *to && row.is(agent, home.as_deref()));
    for row in rows {
        let change = Action::Assist {
            machine: row.machine.clone(),
            to: row.account.clone(),
            agent: row.agent.clone(),
            home: row.home.clone(),
            assisting: true,
            until: row.until,
            weekly: row.weekly,
            daily: row.daily,
            five_hour: row.five_hour,
            turns: row.turns,
        };
        book.machine_log
            .push(before, &book.directory.accounts, actor.clone(), change, Outcome::Done)
            .map_err(|error| format!("recording the common limits: {error}"))?;
    }
    Ok(())
}

pub(super) fn existing(directory: &Directory, change: &Change) -> Option<Arc<Assist>> {
    let Change::Assist { machine, to, agent, home, assisting: true, replaces, direct: None, purge, .. } = change else {
        return None;
    };
    if !replaces.is_empty() || !purge.is_empty() {
        return None;
    }
    let machine = directory.canonical(machine);
    directory
        .assists
        .iter()
        .find(|row| row.machine == *machine && row.account == *to && row.is(agent, home.as_deref()))
        .cloned()
}

/// Select the ordering before waiting for the writer. This is a hint:
/// the effective grants are compared again after applying the change.
pub(super) fn numeric(directory: &Directory, account: &fastctx_types::AccountName, change: &Change) -> bool {
    let Change::Assist { edit: Some(edit), until, weekly, daily, share, manages, .. } = change else {
        return false;
    };
    let Some(row) = existing(directory, change) else { return false };
    if matches!(edit, AssistEdit::Limits(_)) {
        return true;
    }
    if super::held_machine(directory, account, &row.machine).is_err() {
        // A co-manager can change only a share, but older records may
        // also gain an explicit co-management flag on that first edit.
        return row.manages.is_some();
    }
    let mut next = (*row).clone();
    next.weekly = *weekly;
    next.daily = *daily;
    next.share = share.or_else(|| row.share.filter(|_| row.weekly.is_some() && row.weekly == *weekly));
    next.until = *until;
    next.manages = manages.or(row.manages);
    same_grant(&row, &next)
}

/// Compare every field except the five limits. In particular a change
/// in implicit co-management is an authority change.
pub(super) fn same_audience(directory: &Directory, before: &Assist) -> bool {
    directory.assists.iter().find(|row| row.same(before)).is_some_and(|after| same_grant(before, after))
}

pub(crate) fn same_grant(before: &Assist, after: &Assist) -> bool {
    if before.manages() != after.manages() {
        return false;
    }
    let mut row = before.clone();
    row.weekly = after.weekly;
    row.daily = after.daily;
    row.five_hour = after.five_hour;
    row.turns = after.turns;
    row.share = after.share;
    &row == after
}

pub(super) struct Audience {
    pub row: Arc<Assist>,
    pub common: bool,
}

// Keep a bulk edit bounded even if the login serves hundreds of accounts.
// Everything outside this small first batch follows the ordinary coalesced
// path, including sessions that need a whole new directory.
const PROMPT_READERS: usize = 8;

/// The edit is already committed. The index selects whom to tell promptly,
/// not what they may see: push_views still authorizes each new projection.
pub(super) fn changed(hub: &Hub, editor: &Origin, audience: Audience) {
    let row = &audience.row;
    hub.configuration_changed_for(Vec::new(), vec![row.machine.clone()]);
    let mut targets = BTreeSet::from([editor.name.clone(), row.machine.clone()]);
    {
        let store = hub.store();
        let view = store.indexed();
        let mut include = |account| {
            for &i in view.logged(account).iter().take(PROMPT_READERS) {
                if targets.len() >= PROMPT_READERS {
                    return false;
                }
                targets.insert(view.all.members[i].name.clone());
            }
            targets.len() < PROMPT_READERS
        };
        if include(&row.account) && audience.common {
            for &i in view.assists_by_machine(&row.machine) {
                let grant = &view.all.assists[i];
                if grant.account != row.account && grant.is(&row.agent, row.home.as_deref()) && !include(&grant.account)
                {
                    break;
                }
            }
        }
    }
    let readers = {
        let sessions = hub.sessions();
        targets
            .into_iter()
            .filter_map(|name| {
                let session = sessions.get(&name).filter(|s| s.view_deltas)?;
                Some((name, session.key, session.generation, session.out.clone()))
            })
            .collect()
    };
    hub.push_views(readers);
}
