//! An operator moves one login, not a machine or an account. Only current
//! grants can move. The signed list is a fence, never a backup of access.
use crate::{Hub, origin::Origin};
use fastctx_net::{
    directory::{Assist, Directory},
    login_transfer::Ticket,
    sign::Signed,
    wire::Told,
};
use fastctx_types::machine_log::{Action, Actor, Outcome};
use jiff::Timestamp;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Run the same grant merge on a disposable copy before the first live
/// rename. The real publication repeats every check under the write gate.
pub(super) fn check(
    hub: &Hub,
    origin: &Origin,
    generation: u64,
    offer: &Signed,
    home: &Path,
    rooms: &[Signed],
) -> Result<Told, String> {
    if rooms.len() > 32 {
        return Err("too many residence checks in a single request".into());
    }
    let snapshot = hub.store();
    let ticket = Ticket::verified(offer, &snapshot.hub.id, &snapshot.book.directory)?;
    if origin.name != ticket.target.name || origin.key != ticket.target.key {
        return Err("only the designated receiver may check this offer".into());
    }
    ticket.check_home(home)?;
    origin.check(&snapshot.book.directory)?;
    {
        let sessions = hub.sessions();
        if sessions.contains_key(&ticket.source.name)
            || !sessions
                .get(&origin.name)
                .is_some_and(|s| s.generation == generation && s.key == origin.key && s.codex_budgets)
        {
            return Err("wait for the source to stop and the receiving workbench to be online".into());
        }
    }
    let sender = snapshot.letters.member(&ticket.source.name).ok_or("the old mailbox is unavailable")?;
    use std::sync::atomic::Ordering;
    if sender.backlog.writing.load(Ordering::Acquire) > 0
        || sender.backlog.held.load(Ordering::Acquire) > 0
        || (!sender.backlog.counted.load(Ordering::Acquire) && sender.record.load_full().is_some_and(|s| s.next > 1))
    {
        return Err("new mail arrived while the source was stopped; let it receive the mail and retry".into());
    }
    let mut preview = snapshot.book.directory.clone();
    move_rows(&mut preview, &ticket, home)?;
    drop(snapshot);
    for proof in rooms {
        crate::account_records::residence::Permit::verified(hub, origin, offer, proof)?;
    }
    Ok(Told::Done)
}

pub(super) fn receive(
    hub: &Hub,
    origin: &Origin,
    generation: u64,
    offer: Signed,
    home: PathBuf,
) -> Result<Told, String> {
    let snapshot = hub.store();
    let ticket = Ticket::verified(&offer, &snapshot.hub.id, &snapshot.book.directory)?;
    if origin.key != ticket.target.key || origin.name != ticket.target.name {
        return Err("only the designated computer can receive the login".into());
    }
    ticket.check_home(&home)?;
    drop(snapshot);
    let seal = hub.assets.seal_held();
    if seal.is_some() {
        return Err("assets are sealed; no assistance can move".into());
    }
    let mut store = hub.edit_store();
    origin.check(&store.book.directory)?;
    ticket.check(&store.hub.id, &store.book.directory)?;
    {
        let sessions = hub.sessions();
        if sessions.contains_key(&ticket.source.name) {
            return Err("the source must stay stopped until the transfer is acknowledged".into());
        }
        if !sessions
            .get(&origin.name)
            .is_some_and(|s| s.generation == generation && s.key == origin.key && s.codex_budgets)
        {
            return Err("the receiving session changed or cannot enforce limits".into());
        }
    }
    let expired = crate::assists::end_due(&mut store, Timestamp::now()).map_err(|e| e.to_string())?;
    let before = store.book.clone();
    let result = (|| {
        let mut actions = move_rows(&mut store.book.directory, &ticket, &home)?;
        let Some(last) = actions.pop() else { return Ok(false) };
        let actor = Actor {
            account: Some(ticket.owner.clone()),
            authenticated: true,
            member: Some(origin.name.clone()),
            peer: None,
        };
        store.book_edit = crate::store::BookEdit::Relations(&["lends", "plans", "acting"]);
        let book = &mut *store.book;
        // A user's permission for a computer to work on their other
        // computers is not a property of a login. Never manufacture it.
        book.directory.settle_acting(&before.directory);
        for action in actions {
            book.machine_log
                .push(&before.directory, &book.directory.accounts, actor.clone(), action, Outcome::Done)
                .map_err(|e| e.to_string())?;
        }
        crate::machine_log::effects(&mut store, &before.directory, &actor, &last)?;
        crate::machine_log::keep(&mut store, &before.directory, actor, last, Outcome::Done)?;
        Ok::<_, String>(true)
    })();
    if result.is_err() {
        store.book = before;
        store.book_edit = crate::store::BookEdit::Full;
    }
    drop(store);
    drop(seal);
    if expired || matches!(result, Ok(true)) {
        hub.relations_changed();
    }
    if expired {
        crate::purges::tell(hub, None);
    }
    result.map(|_| Told::Done)
}

/// A guest's workbench host is not logged in as the guest. Move its
/// registration and custody only. Permission to reach the guest's
/// machines remains a separate, user-initiated decision.
pub(crate) async fn place(
    hub: &Arc<Hub>,
    origin: Origin,
    generation: u64,
    offer: Signed,
    appointment: Signed,
    streams: Vec<(String, fastctx_types::assets::Release)>,
) -> Result<Told, String> {
    if streams.len() > 128 || streams.iter().any(|(n, _)| n.len() > 256) {
        return Err("too many streams in the guest handoff".into());
    }
    let checking = hub.clone();
    let permit = fastctx_platform::task::blocking(move || {
        let permit = crate::account_records::residence::Permit::verified(&checking, &origin, &offer, &appointment)?;
        {
            let sessions = checking.sessions();
            if sessions.contains_key(&permit.ticket.source.name)
                || !sessions
                    .get(&origin.name)
                    .is_some_and(|s| s.key == origin.key && s.generation == generation && s.codex_budgets)
            {
                return Err("the guest handoff changed connections".into());
            }
        }
        if permit.ticket.owner == permit.room.account {
            if !streams.is_empty() {
                return Err("personal streams require individual holder verification".into());
            }
        } else {
            crate::assets::transfer::guest(&checking, &permit, &streams)?;
        }
        Ok::<_, String>(permit)
    })
    .await?;
    permit.publish(hub).await?;
    Ok(Told::Done)
}

fn log(row: &Assist, assisting: bool) -> Action {
    Action::Assist {
        machine: row.machine.clone(),
        to: row.account.clone(),
        agent: row.agent.clone(),
        home: row.home.clone(),
        assisting,
        until: row.until,
        weekly: row.weekly,
        daily: row.daily,
        five_hour: row.five_hour,
        turns: row.turns,
    }
}

fn move_rows(directory: &mut Directory, ticket: &Ticket, home: &Path) -> Result<Vec<Action>, String> {
    let mut actions = Vec::new();
    let (from, to) = (&ticket.source.name, &ticket.target.name);
    let mut accounts = BTreeSet::new();
    let checked = |row: &Assist| row.grant.is_some() && row.grants().all(|id| ticket.grants.contains(id));
    let mut moved = Vec::new();
    for (i, row) in directory.assists.iter().enumerate() {
        if row.agent != ticket.agent {
            continue;
        }
        if row.machine == *to && row.home.as_deref() == Some(home) && !checked(row) {
            return Err("the new directory already has another assistance".into());
        }
        if row.machine != *from || !ticket.homes.contains(&row.home) {
            continue;
        }
        if !checked(row) || !accounts.insert(row.account.clone()) {
            return Err("the source login's grants changed or are ambiguous; review them before proceeding".into());
        }
        for other in directory.assists.iter().filter(|a| a.machine == *to && a.account == row.account) {
            if other.is(&row.agent, Some(home)) || (other.direct == Some(false)) != (row.direct == Some(false)) {
                return Err("the destination already has a conflicting assistance or direct-link policy".into());
            }
        }
        moved.push(i);
    }
    for i in moved {
        let row = Arc::make_mut(&mut directory.assists[i]);
        actions.push(log(row, false));
        row.machine = to.clone();
        row.home = Some(home.to_owned());
        actions.push(log(row, true));
    }
    let mut found =
        directory.plans.iter().any(|p| p.agent == ticket.agent && p.machine == *to && p.home.as_deref() == Some(home));
    for plan in &mut directory.plans {
        if plan.agent != ticket.agent || plan.machine != *from || !ticket.homes.contains(&plan.home) {
            continue;
        }
        if found {
            return Err("more than one plan would apply to the moved login".into());
        }
        let plan = Arc::make_mut(plan);
        actions.push(Action::Plan {
            machine: from.clone(),
            agent: ticket.agent.clone(),
            home: plan.home.clone(),
            plan: None,
        });
        plan.machine = to.clone();
        plan.home = Some(home.to_owned());
        actions.push(Action::Plan {
            machine: to.clone(),
            agent: ticket.agent.clone(),
            home: plan.home.clone(),
            plan: Some(plan.plan),
        });
        found = true;
    }
    Ok(actions)
}
