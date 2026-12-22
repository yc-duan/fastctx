//! Changes an account makes on its hub (`fastctx_net::wire::Change`): which
//! of its machines it shares and which agents' logins assist others, which
//! machines of others still act for it, its devices, tokens and password,
//! its projects; and, for the super administrator, the accounts and the
//! hub's settings (`world-network.md`, 账号只有两级).
//!
//! A change is made as an account, and the member asking must be logged in
//! to it: what an account allows is decided by someone who typed its
//! password on that device, never by a machine that merely acts for it.
//! Opening a project is the one change a machine acting for an account may
//! make for it, as a resident working there opens one.

mod admission;
mod limits;
pub(crate) use limits::same_grant;
pub(crate) mod submission;

use std::sync::Arc;

use fastctx_net::directory::{Account, Assist, Level, LoginPlan, Project, Share};
use fastctx_net::login::HubSecrets;
use fastctx_net::sign::{Bytes, PublicKey};
use fastctx_net::token::{Token, TokenSecret};
use fastctx_net::wire::{Change, Refusal, Told};
use fastctx_types::machine_log::{Actor, Outcome};
use fastctx_types::{AccountName, MachineName};
use jiff::Timestamp;

use crate::store::{Removed, Store, TokenRecord};
use crate::{Hub, Out};

/// Makes `change` as `account`, asked by the member `asker`. Returns the
/// answer, and the sessions the change ends, with why: the caller ends them
/// once the answer is on its way (`end`), so a member that renamed or
/// removed itself hears that it did.
pub(crate) fn change(
    hub: &Hub,
    asker: &crate::origin::Origin,
    account: &AccountName,
    change: Change,
) -> (Result<Told, String>, Vec<(MachineName, Refusal)>) {
    change_checked(hub, asker, account, change, |_, _| Ok(()))
}

/// Checks a submission's execution condition under the catalog writer,
/// before assistance expiration or any other mutation.
pub(super) fn change_checked(
    hub: &Hub,
    asker: &crate::origin::Origin,
    account: &AccountName,
    change: Change,
    check: impl FnOnce(&Store, &Change) -> Result<(), String>,
) -> (Result<Told, String>, Vec<(MachineName, Refusal)>) {
    let mut ended = Vec::new();
    let configuration = crate::manage_edit::configuration(&change);
    let touches = crate::manage_edit::touches(account, &change);
    let relation = crate::manage_edit::relation(&change);
    let renaming = matches!(change, Change::Rename { .. });
    let dissolving = matches!(change, Change::Dissolve { .. });
    let deleting = match &change {
        Change::DeleteProject { town } => Some(town.clone()),
        _ => None,
    };
    let deleting_account = matches!(change, Change::DeleteAccount { .. });
    let pacing = matches!(change, Change::BackgroundRate { .. });
    let purges = hub.store().book.purges.last;
    let (told, reconcile, limited) = match made(hub, asker, account, change, &mut ended, renaming, check) {
        Ok(told) => told,
        Err(reason) => return (Err(reason), Vec::new()),
    };
    // An assistance ended for good, by this change or past its deadline:
    // its machine is asked to close it, from the directory committed.
    let purging = hub.store().book.purges.last != purges;
    if ended.iter().any(|(_, refusal)| matches!(refusal, Refusal::Removed { .. })) {
        let (dir, log) = (hub.store().dir().to_path_buf(), hub.log.clone());
        fastctx_platform::task::spawn_blocking(move || {
            if let Err(error) = crate::store::Store::clear_trash(&dir) {
                log.line(format_args!(
                    "deleting the letters of machines taken off: {error}; done when the hub opens next"
                ));
            }
        });
    }
    if let Some(town) = deleting {
        crate::ledger::delete(hub, town);
    }
    if deleting_account {
        crate::forget::accounts::tell(hub, None);
    }
    if relation
        && !reconcile
        && let Some(audience) = limited
    {
        limits::changed(hub, asker, audience);
    } else if configuration && !reconcile {
        match touches {
            Some((accounts, machines)) => hub.configuration_changed_for(accounts, machines),
            None => hub.configuration_changed(),
        }
    } else if relation && !reconcile {
        hub.relations_changed();
    } else {
        hub.changed();
    }
    if dissolving {
        crate::dissolve::changed(hub);
    }
    if pacing {
        hub.pace.set_rate(hub.store().hub.background_rate);
    }
    if purging {
        crate::purges::tell(hub, None);
    }
    (Ok(told), ended)
}

/// Ends the sessions a change ended.
pub(crate) fn end(hub: &Hub, ended: Vec<(MachineName, Refusal)>) {
    for (name, refusal) in ended {
        if let Some(session) = hub.sessions().get(&name) {
            let _ = session.out.send(Out::End(refusal));
        }
    }
}

fn made(
    hub: &Hub,
    asker: &crate::origin::Origin,
    account: &AccountName,
    change: Change,
    ended: &mut Vec<(MachineName, Refusal)>,
    renaming: bool,
    check: impl FnOnce(&Store, &Change) -> Result<(), String>,
) -> Result<(Told, bool, Option<limits::Audience>), String> {
    {
        // A hub put back keeps every asset sealed, and grants no access
        // until it is reopened (design §17); the seal is held while a grant
        // commits, so none slips in as the hub seals. Opening the seal the
        // hub put on as it started holds it the same way, taken before the
        // directory as every holder takes it, and lets it go only once the
        // opening is written in the hub's log.
        let grants = matches!(
            &change,
            Change::Share { shared: true, .. }
                | Change::Assist { assisting: true, .. }
                | Change::ShareProject { shared: true, .. }
                | Change::MoveProject { .. }
        );
        let opening = matches!(&change, Change::OpenAssets);
        // Nor is an account's configuration written meanwhile: a view gives
        // it whole to every machine logged in to the account, a login taken
        // back after the copy among them (design §28.41).
        let configures = matches!(&change, Change::Profile { .. } | Change::Collab { .. } | Change::Subagents { .. });
        let mut seal = opening.then(|| hub.assets.opening());
        let limits_only = grants && limits::numeric(&hub.store().book.directory, account, &change);
        let grant =
            (grants || configures).then(|| if limits_only { hub.assets.limit_edit() } else { hub.assets.seal_held() });
        if grant.as_ref().is_some_and(|held| held.is_some()) {
            return Err(
                "every asset is sealed until the hub is reopened: no access is granted and no account's configuration is written meanwhile"
                    .into(),
            );
        }
        let mut store = hub.edit_store();
        asker.check(&store.book.directory)?;
        check(&store, &change)?;
        // An assistance past its deadline is ended first, as the hub's own
        // doing, so no change is made over it: letting that login assist
        // again is a new assistance, which the account uses again before
        // its machine acts for it once more.
        let expired = crate::assists::end_due(&mut store, Timestamp::now())
            .map_err(|error| format!("the hub could not end an assistance past its deadline: {error}"))?;
        let reconcile = expired || !store.acting_clean || store.moves.iter().any(crate::moving::Incoming::forwarding);
        let held = seal.as_deref().cloned();
        let before = limits::existing(&store.book.directory, &change).map(|row| {
            (
                row,
                store.book.directory.acting.clone(),
                matches!(&change, Change::Assist { edit: Some(fastctx_net::wire::AssistEdit::Limits(_)), .. }),
            )
        });
        let result = commit(&mut store, asker, account, change, |store, super_, change| {
            let told = apply(hub, store, asker, account, super_, change, ended)?;
            if limits_only && store.changes_authority(&store.book_edit) {
                return Err("the assistance changed before the limits were saved; read the login again".into());
            }
            if opening {
                crate::assets::Assets::openable(held.as_ref().unwrap_or(&None))?;
            }
            Ok(told)
        });
        match result {
            Ok(told) => {
                if opening && let Some(seal) = seal.as_mut() {
                    **seal = None;
                    // Judged to show nothing put back as the seal opened, what
                    // was brought is not judged again at each start (AM01).
                    if let Err(error) = crate::assets::brought::forget(&hub.assets) {
                        hub.log.line(format_args!("forgetting what was brought while sealed: {error}"));
                    }
                }
                // Names and letters move only after their directory commit.
                if renaming {
                    match store.settle_names() {
                        Ok(said) => {
                            for line in said {
                                hub.log.line(format_args!("{line}"));
                            }
                        }
                        Err(error) => hub.log.line(format_args!(
                            "moving what is kept for a renamed machine: {error}; it is moved when the hub starts again"
                        )),
                    }
                }
                for (name, refusal) in ended.iter() {
                    if matches!(refusal, Refusal::Removed { .. })
                        && let Err(error) = store.forget_letters(name)
                    {
                        hub.log.line(format_args!(
                            "setting aside the letters of {name}, taken off: {error}; done when the hub opens next"
                        ));
                    }
                }
                let limited = before.and_then(|(row, acting, common)| {
                    let now = &store.book.directory;
                    (acting == now.acting && limits::same_audience(now, &row))
                        .then_some(limits::Audience { row, common })
                });
                Ok((told, reconcile, limited))
            }
            Err(reason) => {
                hub.machine_log_changed.notify_one();
                drop(store);
                if expired {
                    hub.changed();
                }
                Err(reason)
            }
        }
    }
}

/// Runs the authorized edit and commits its audit in the same transaction.
/// Callers own the catalog writer. All earlier book changes, including
/// assistance expiration, must already be committed.
pub(crate) fn commit(
    store: &mut Store,
    asker: &crate::origin::Origin,
    account: &AccountName,
    change: Change,
    apply: impl FnOnce(&mut Store, bool, Change) -> Result<Told, String>,
) -> Result<Told, String> {
    let edit = crate::manage_edit::rows(store, account, &change);
    let settle = !crate::manage_edit::configuration(&change) || !store.acting_clean;
    store.book_edit = edit.clone();
    let before = store.book.clone();
    let action = crate::machine_log::action(&change, &before, &store.hub);
    let authenticated = may_change(&store.indexed(), &change, asker, account);
    let actor = Actor { account: Some(account.clone()), authenticated, member: Some(asker.name.clone()), peer: None };
    let before_hub = store.hub.clone();
    let result = (|| {
        let found =
            store.indexed().account(account).cloned().ok_or_else(|| format!("there is no account {account}"))?;
        if found.locked {
            return Err(format!("the account {account} is locked"));
        }
        if !may_change(&store.indexed(), &change, asker, account) {
            return Err(format!("{asker} is not logged in to the account {account}"));
        }
        let super_ = found.level == Level::Super;
        let common_limits = limits::check(&store.book.directory, &change)?;
        let told = apply(store, super_, change)?;
        if common_limits {
            limits::log_others(store, &before.directory, &actor, &action)?;
        }
        if settle {
            store.book.directory.settle_acting(&before.directory);
            crate::machine_log::effects(store, &before.directory, &actor, &action)?;
        }
        let committed = match &told {
            Told::CollabWritten { version } => fastctx_types::machine_log::Action::Collab { version: *version },
            Told::ProfileWritten { version } => fastctx_types::machine_log::Action::Profile { version: *version },
            _ => action.clone(),
        };
        crate::machine_log::keep(store, &before.directory, actor.clone(), committed, Outcome::Done)?;
        Ok(told)
    })();
    match result {
        Ok(told) => Ok(told),
        Err(reason) => {
            store.book = before;
            store.book_edit = if edit.is_full() { crate::store::BookEdit::Full } else { crate::store::BookEdit::Audit };
            if store.hub != before_hub {
                store.hub = before_hub;
                store.save_hub().map_err(|error| format!("restoring the hub's settings: {error}"))?;
            }
            let directory = store.book.directory.clone();
            crate::machine_log::keep(store, &directory, actor, action, Outcome::Refused { reason: reason.clone() })?;
            Err(reason)
        }
    }
}

fn apply(
    hub: &Hub,
    store: &mut Store,
    asker: &MachineName,
    account: &AccountName,
    super_: bool,
    change: Change,
    ended: &mut Vec<(MachineName, Refusal)>,
) -> Result<Told, String> {
    let need_super =
        || if super_ { Ok(()) } else { Err(format!("the account {account} is not the hub's super administrator")) };
    match change {
        Change::History { on } => {
            let _classic = crate::account_records::transition::editing(hub, account)?;
            history(store, account, on)
        }
        Change::Collab { mut collab } => {
            collab.validate()?;
            let found = store
                .book
                .directory
                .accounts
                .iter_mut()
                .find(|found| found.name == *account)
                .map(Arc::make_mut)
                .expect("checked");
            collab.keep_unsaid(found.collab.as_ref());
            let version = found.collab.as_ref().map_or(0, |current| current.version);
            if collab.version != version {
                return Err(format!(
                    "model collaboration changed: version {} was read, current version is {version}",
                    collab.version
                ));
            }
            collab.version = version.checked_add(1).ok_or("model collaboration version cannot be incremented")?;
            let version = collab.version;
            found.collab = Some(collab);
            Ok(Told::CollabWritten { version })
        }
        Change::Profile { mut profile } => {
            let directory = &store.book.directory;
            let current = directory.account(account).expect("checked").profile.clone().unwrap_or_default();
            // Settings with their own change stay as they are: a client from
            // before one of them knows no such field and would write it away.
            profile.subagents = current.subagents.clone();
            profile.memory = current.memory;
            profile.layer = current.layer;
            if profile.antigravity.is_none() {
                profile.antigravity = current.antigravity.clone();
            }
            if profile.prompts.is_none() {
                profile.prompts = current.prompts.clone();
            }
            profile.validate()?;
            // A server a command starts is kept on a machine the account may
            // run commands on; one it was given before stays until removed.
            for (name, entry) in &mut profile.servers {
                let fastctx_types::profile::Entry::Command { machine } = entry else { continue };
                let kept = matches!(
                    current.servers.get(name),
                    Some(fastctx_types::profile::Entry::Command { machine: before }) if before == machine
                );
                if kept {
                    continue;
                }
                if !directory.rights(account, machine).hands {
                    return Err(format!("{account} may not run commands on {machine}"));
                }
                *machine = directory.canonical(machine).clone();
            }
            if profile.version != current.version {
                return Err(format!(
                    "the profile changed: version {} was read, current version is {}",
                    profile.version, current.version
                ));
            }
            profile.version = current.version.checked_add(1).ok_or("the profile version cannot be incremented")?;
            let version = profile.version;
            let found = store
                .book
                .directory
                .accounts
                .iter_mut()
                .find(|found| found.name == *account)
                .map(Arc::make_mut)
                .expect("checked");
            found.profile = Some(profile);
            Ok(Told::ProfileWritten { version })
        }
        Change::MemorySettings { version, enabled } => {
            let found = store
                .book
                .directory
                .accounts
                .iter_mut()
                .find(|found| found.name == *account)
                .map(Arc::make_mut)
                .expect("checked");
            let mut profile = found.profile.clone().unwrap_or_default();
            if version != profile.version {
                return Err(format!(
                    "the profile changed: version {version} was read, current version is {}",
                    profile.version
                ));
            }
            profile.memory = enabled;
            profile.version = version.checked_add(1).ok_or("the profile version cannot be incremented")?;
            let version = profile.version;
            found.profile = Some(profile);
            Ok(Told::ProfileWritten { version })
        }
        Change::Layer { version, layer } => {
            // A phone asking is an app from before the workbench opened in
            // each login: the machines that open it by login would not
            // follow. A machine asking keeps it by account still, and
            // gates by it.
            if store
                .book
                .directory
                .member(asker)
                .is_some_and(|member| member.kind == fastctx_net::directory::Kind::Phone)
            {
                return Err(fastctx_types::layers::MOVED.into());
            }
            let found = store
                .book
                .directory
                .accounts
                .iter_mut()
                .find(|found| found.name == *account)
                .map(Arc::make_mut)
                .expect("checked");
            let mut profile = found.profile.clone().unwrap_or_default();
            if version != profile.version {
                return Err(format!(
                    "the profile changed: version {version} was read, current version is {}",
                    profile.version
                ));
            }
            profile.layer = Some(layer);
            profile.version = version.checked_add(1).ok_or("the profile version cannot be incremented")?;
            let version = profile.version;
            found.profile = Some(profile);
            Ok(Told::ProfileWritten { version })
        }
        Change::Subagents { version, subagents } => {
            if let Some(config) = &subagents {
                config.validate()?;
            }
            let found = store
                .book
                .directory
                .accounts
                .iter_mut()
                .find(|found| found.name == *account)
                .map(Arc::make_mut)
                .expect("checked");
            let mut profile = found.profile.clone().unwrap_or_default();
            if version != profile.version {
                return Err(format!(
                    "the profile changed: version {version} was read, current version is {}",
                    profile.version
                ));
            }
            profile.subagents = subagents;
            profile.version = version.checked_add(1).ok_or("the profile version cannot be incremented")?;
            let version = profile.version;
            found.profile = Some(profile);
            Ok(Told::ProfileWritten { version })
        }
        Change::Share { machine, to, shared, jobs } => {
            let directory = &mut store.book.directory;
            // What was shared with an account is its to give back, a
            // visitor's machine too, which it does not hold.
            let given_back = !shared
                && to == *account
                && directory.shares.iter().any(|share| share.account == to && directory.same(&share.machine, &machine));
            let owner = match directory.member(&machine).and_then(|member| member.home.clone()) {
                Some(owner) if given_back => owner,
                _ => held_machine(directory, account, &machine)?,
            };
            other_account(directory, &owner, &to, &machine)?;
            // A visitor shares its own machines, with whoever it names, and
            // none it was given; its own are not held by those it shares them
            // with, so nobody passes them on.
            if shared && directory.is_visitor(account) && owner != *account {
                return Err(fastctx_types::sharing::VISITOR_SHARES_ITS_OWN.into());
            }
            let machine = directory.canonical(&machine).clone();
            if shared && crate::hub_machine::protected(hub, store, &machine) {
                return Err(fastctx_types::sharing::HUB_NOT_SHARED.into());
            }
            let directory = &mut store.book.directory;
            if shared && jobs == Some(0) {
                return Err("the most jobs at once is a number above zero".to_string());
            }
            let before =
                directory.shares.iter().find(|existing| existing.machine == machine && existing.account == to).cloned();
            directory.shares.retain(|existing| existing.machine != machine || existing.account != to);
            if shared {
                // Whole access the account has already stays in force; new
                // whole access to a machine that keeps files waits until the
                // machine has cleared what the account may not see, and every
                // share of it still waiting waits for the new holders too
                // (sync v2 design §6.3).
                // Only a machine that speaks this asset sync clears; an older
                // one is given the share at once, as before.
                let keeps_files = directory
                    .member(&machine)
                    .is_some_and(|member| member.is_machine() && !member.managed && hub.assets.spoken(&member.key));
                let pending = match &before {
                    Some(before) => before.pending,
                    None if keeps_files => Some(crate::shares::UNSET),
                    None => None,
                };
                if let (None, Some(_)) = (&before, pending) {
                    crate::shares::wait_anew(directory, &machine);
                }
                let basis = before.as_ref().and_then(|before| before.basis.clone());
                directory.shares.push(Arc::new(Share {
                    machine,
                    account: to,
                    jobs: jobs.filter(|_| shared),
                    pending,
                    basis,
                }));
            }
            Ok(Told::Done)
        }
        Change::Assist {
            machine,
            to,
            agent,
            home,
            assisting,
            until,
            weekly,
            daily,
            five_hour,
            turns,
            share,
            manages,
            direct,
            purge,
            replaces,
            edit,
        } => {
            let directory = &mut store.book.directory;
            let common_limits = matches!(edit, Some(fastctx_net::wire::AssistEdit::Limits(_)));
            let codex = agent.as_str() == "codex";
            if assisting
                && codex
                && !common_limits
                && (share.is_some_and(|p| p > 0) || manages == Some(true))
                && !hub.sessions().get(directory.canonical(&machine)).is_some_and(|session| session.codex_budgets)
            {
                return Err("update and connect the Codex login's machine before setting a weekly share".into());
            }
            let owner = match held_machine(directory, account, &machine) {
                Ok(owner) => owner,
                // Not its machine: one who manages the login with its owner
                // sets a share, and anyone else is told what a holder is.
                Err(denied) => {
                    if common_limits || !purge.is_empty() || !replaces.is_empty() {
                        return Err(denied);
                    }
                    let login = (&machine, &agent, home.as_deref());
                    return match set_share(directory, account, login, &to, assisting, share) {
                        Some(set) => set.map(|()| Told::Done),
                        None => Err(denied),
                    };
                }
            };
            other_account(directory, &owner, &to, &machine)?;
            // Whether an account's machines link with the machine directly
            // is its owner's alone to say: one the machine is shared with
            // whole holds it, and does not say where it is reached from.
            if direct.is_some() && owner != *account {
                return Err(format!("only the owner of {machine} says whether {to}'s machines link with it directly"));
            }
            // A visitor gives nothing; ending an assistance on a machine it
            // holds gives nothing either (`net-sharing-and-assist`
            // 2026-10-23: 访客收到的共享一样管，只收不给).
            if assisting && directory.is_visitor(account) {
                return Err(fastctx_types::sharing::VISITOR_GIVES_NOTHING.into());
            }
            let machine = directory.canonical(&machine).clone();
            if assisting && directory.member(&machine).is_some_and(|member| member.managed) {
                return Err(format!("{machine} is a managed machine: its agents work for no one"));
            }
            if assisting && directory.is_visitor(&owner) {
                return Err(format!("{machine} is a visitor's machine, and a visitor's agents assist no one"));
            }
            // Antigravity's logins work for those who may work on their
            // machine alone (用户 2026-12-07: 他不开协助功能).
            if assisting && agent.as_str() == "antigravity" {
                return Err("an Antigravity login assists no one".to_string());
            }
            if assisting && until.is_some_and(|until| until <= Timestamp::now()) {
                return Err("the assistance's deadline has already passed".to_string());
            }
            if assisting && five_hour.is_some_and(|share| share == 0 || share > 100) {
                return Err("the share of the five-hour window is a percent from 1 to 100".to_string());
            }
            if assisting && daily.is_some_and(|daily| daily.0 == 0) {
                return Err("the daily allowance is an amount above zero".to_string());
            }
            if assisting && turns == Some(0) {
                return Err("the most turns at once is a number above zero".to_string());
            }
            // Zero explicitly clears a Codex share. An old editor that
            // omits it must not turn an existing grant into unlimited use.
            let clear = codex && share == Some(0);
            if assisting && !clear && share.is_some_and(|share| share == 0 || share > 100) {
                return Err("the share of the login's week is a percent from 1 to 100".to_string());
            }
            // A Claude Code login assists an account up to a share of its
            // week, or with them managing it; one said not to manage is given
            // a share (用户 2026-11-19: 其余的人一律有份额).
            if assisting
                && agent.as_str() == "claude"
                && manages == Some(false)
                && share.is_none()
                && weekly.is_none()
                && daily.is_none()
            {
                return Err("give the account a share of the login's week, or have it manage the login".to_string());
            }
            if assisting && manages == Some(true) && !codex && agent.as_str() != "claude" {
                return Err("only Claude Code and Codex subscriptions support co-management".to_string());
            }
            if assisting && !purge.is_empty() {
                return Err("an assistance is ended for good, not given so".to_string());
            }
            if common_limits {
                for row in &mut directory.assists {
                    if row.machine == machine && row.is(&agent, home.as_deref()) {
                        let row = Arc::make_mut(row);
                        row.five_hour = five_hour;
                        row.turns = turns;
                    }
                }
                return Ok(Told::Done);
            }
            // The other spellings of the login this one takes the place of:
            // each must assist the account now, as its giver was shown.
            let mut replaced = Vec::new();
            for spelling in &replaces {
                if *spelling == home {
                    continue;
                }
                let found = directory.assists.iter().find(|existing| {
                    existing.machine == machine
                        && existing.account == to
                        && existing.agent == agent
                        && existing.home == *spelling
                });
                match found {
                    Some(found) => replaced.push(found.clone()),
                    None => {
                        return Err(format!("the login does not assist {to} as shown; look at its assistance again"));
                    }
                }
            }
            // A sender that knows no shares (an earlier release) sends the
            // weekly dollars it was shown and no share: where those dollars
            // are what was kept, it changed something else of the
            // assistance, and the share it does not know stays. Other dollars
            // are a limit it set in dollars.
            let kept = directory.assists.iter().find(|existing| {
                existing.machine == machine
                    && existing.account == to
                    && existing.agent == agent
                    && existing.home == home
            });
            let share = if codex {
                if clear {
                    None
                } else {
                    share.or_else(|| kept.into_iter().chain(replaced.iter()).filter_map(|row| row.share).min())
                }
            } else {
                share.or_else(|| {
                    kept.filter(|kept| kept.weekly.is_some() && kept.weekly == weekly).and_then(|kept| kept.share)
                })
            };
            // Nor does such a sender know who manages the login with its
            // owner: that stays as kept, an assistance it makes anew being
            // one of before the word (`Assist::manages`).
            let manages = manages.or_else(|| kept.and_then(|kept| kept.manages));
            // Which assistance it is stays while what it allows is changed;
            // one given anew is another, never one given before
            // (design-forget-account-v2.md F0). Each kept has its own since
            // the hub opened (`assists::grant_kept`).
            // The spellings it takes the place of keep their grants with it
            // (`Assist::also`): what was born under them stays its own.
            let mut grants: Vec<fastctx_types::access::GrantId> = Vec::new();
            let sources = kept.map(|kept| &**kept).into_iter().chain(replaced.iter().map(|replaced| &**replaced));
            for grant in sources.flat_map(Assist::grants) {
                if !grants.contains(grant) {
                    grants.push(grant.clone());
                }
            }
            // Ended for good: every grant it is, as its giver was shown it.
            if !purge.is_empty() {
                let shown: std::collections::BTreeSet<_> = purge.iter().collect();
                let now: std::collections::BTreeSet<_> = grants.iter().collect();
                if grants.is_empty() || shown != now {
                    return Err(
                        "the assistance is not as it was shown; look at it again before ending it for good".to_string()
                    );
                }
            }
            let mut grants = grants.into_iter();
            let grant = match grants.next() {
                Some(grant) => Some(grant),
                None if assisting => Some(fastctx_types::access::GrantId::from_bytes(
                    fastctx_net::sign::random::<8>()
                        .map_err(|error| format!("choosing the assistance's grant: {error}"))?,
                )),
                None => None,
            };
            let also: Vec<_> = grants.collect();
            // Whether the account's machines link with the machine directly
            // is one word for every login of the machine that assists the
            // account: said now, it is kept on each; not said, it stays as
            // any of them keeps it. That they link is kept as nothing said.
            let said = direct.is_some();
            let direct = match direct {
                Some(true) => None,
                Some(false) => Some(false),
                None => directory
                    .assists
                    .iter()
                    .find(|existing| existing.machine == machine && existing.account == to)
                    .and_then(|existing| existing.direct),
            };
            let (of_machine, of_account) = (machine.clone(), to.clone());
            let assist = Assist {
                machine,
                account: to,
                agent,
                home,
                until: until.filter(|_| assisting),
                weekly: weekly.filter(|_| assisting),
                daily: daily.filter(|_| assisting),
                five_hour: five_hour.filter(|_| assisting),
                turns: turns.filter(|_| assisting),
                share: share.filter(|_| assisting),
                manages: manages.filter(|_| assisting),
                direct: direct.filter(|_| assisting),
                grant,
                also,
            };
            directory.assists.retain(|existing| {
                (assisting || !existing.same(&assist)) && !replaced.iter().any(|other| existing.same(other))
            });
            if assisting {
                if let Some(existing) = directory.assists.iter_mut().find(|existing| existing.same(&assist)) {
                    *existing = Arc::new(assist);
                } else {
                    directory.assists.push(Arc::new(assist));
                }
                if said {
                    for existing in &mut directory.assists {
                        if existing.machine == of_machine && existing.account == of_account && existing.direct != direct
                        {
                            Arc::make_mut(existing).direct = direct;
                        }
                    }
                }
            } else if !purge.is_empty() {
                // Written with the ending, in the same commit (`commit`).
                crate::purges::begin(
                    store,
                    crate::purges::Ended {
                        grants: assist.grants().cloned().collect(),
                        machine: assist.machine,
                        account: assist.account,
                        agent: assist.agent,
                        home: assist.home,
                        by: Some(account.clone()),
                        audience: Default::default(),
                    },
                )?;
            }
            Ok(Told::Done)
        }
        Change::Plan { machine, agent, home, plan, ultra } => {
            need_super()?;
            let directory = &mut store.book.directory;
            if !directory.member(&machine).is_some_and(|member| member.is_machine()) {
                return Err(format!("there is no machine {machine} on this hub"));
            }
            directory.plans.retain(|known| !(known.machine == machine && known.agent == agent && known.home == home));
            if let Some(plan) = plan {
                let ultra = ultra && plan == fastctx_types::accounts::PlanLabel::Max;
                directory.plans.push(Arc::new(LoginPlan { machine, agent, home, plan, ultra }));
            }
            Ok(Told::Done)
        }
        Change::StopActing { machine } => {
            let directory = &mut store.book.directory;
            directory.acting.retain(|acting| !(acting.account == *account && acting.machine == machine));
            Ok(Told::Done)
        }
        // The hub checks the machine from outside first, which takes time:
        // the control connection hands it to `crate::direct` instead.
        Change::Direct { .. } => Err("direct connections are allowed through their own check".to_string()),
        Change::Remove { name, reason, then } => {
            let directory = &store.book.directory;
            let member = directory.member(&name).cloned().ok_or_else(|| format!("there is no member {name}"))?;
            if then.is_some() {
                may_uninstall(hub, store, &member, account, super_)?;
            }
            let name = member.name.clone();
            if super_ || directory.may_update(account, &name) {
                remove_member(store, &name, Some(account), &reason, false, then, ended)?;
            } else if then.is_some() {
                return Err(format!("only {name}'s owner takes it off the network to uninstall it"));
            } else if member.logins.contains(account) {
                log_out(store, &name, account, Some(account), &reason, ended)?;
            } else {
                return Err(format!("{name} is neither logged in to nor registered under the account {account}"));
            }
            Ok(Told::Done)
        }
        Change::Rename { machine, to } => {
            rename(store, account, super_, &machine, &to, ended)?;
            Ok(Told::Done)
        }
        Change::Group { machine, group } => {
            let group = group.as_deref().map(fastctx_types::accounts::group_name).transpose()?.flatten();
            own_machine(&store.book.directory, account, super_, &machine)?;
            let key = store.book.directory.member(&machine).expect("own_machine found it").key;
            let member = store
                .book
                .directory
                .members
                .iter_mut()
                .find(|member| member.key == key)
                .map(Arc::make_mut)
                .expect("found");
            member.group = group;
            Ok(Told::Done)
        }
        Change::RenameGroup { owner, from, to } => {
            // A group may include machines not shared with the caller:
            // only its owner or administrator renames it (`world-network.md`, 机器的分组).
            let directory = &store.book.directory;
            if owner != *account && (!super_ || directory.is_visitor(&owner)) {
                return Err(format!("the machines of {owner} are not the account {account}'s to group"));
            }
            let to = to.as_deref().map(fastctx_types::accounts::group_name).transpose()?.flatten();
            let positions: Vec<_> = store
                .indexed()
                .owned(&owner)
                .iter()
                .copied()
                .filter(|&at| store.book.directory.members[at].group.as_deref() == Some(from.as_str()))
                .collect();
            let grouped = positions.len();
            for at in positions {
                Arc::make_mut(&mut store.book.directory.members[at]).group = to.clone();
            }
            if grouped == 0 {
                return Err(format!("{owner} has no group {from}"));
            }
            Ok(Told::Done)
        }
        Change::Logout => {
            log_out(store, asker, account, None, "logged out", ended)?;
            Ok(Told::Done)
        }
        Change::Token { register, name, kind, expires, managed, uses, label, way } => {
            let now = Timestamp::now();
            if expires <= now {
                return Err("the token would have expired already".to_string());
            }
            if managed && !(register && kind.is_computer()) {
                return Err("a token for managed machines registers computers".to_string());
            }
            let uses = uses.unwrap_or(1);
            if uses > crate::store::MOST_USES {
                return Err(format!("a code lets in at most {} devices, or any number", crate::store::MOST_USES));
            }
            if uses != 1 && name.is_some() {
                return Err("a token for several computers names none of them: each takes its own name".to_string());
            }
            let label = label.map(|label| label.trim().to_string()).filter(|label| !label.is_empty());
            if label.as_ref().is_some_and(|label| label.chars().count() > 40) {
                return Err("a code's name is at most 40 characters".to_string());
            }
            if let Some(name) = &name {
                if let Some(taken) = crate::login::name_taken(&store.book.directory, name, None) {
                    return Err(taken);
                }
                if let Some(reason) = crate::login::unread(store, name, None) {
                    return Err(reason);
                }
            }
            let secret = TokenSecret::generate().map_err(|error| format!("making the token: {error}"))?;
            store.book.tokens.retain(|record| !record.spent(now));
            store.book.tokens.push(Arc::new(TokenRecord {
                key: secret.key().public(),
                account: account.clone(),
                register,
                name,
                kind,
                expires,
                managed,
                uses,
                label,
                revoked: false,
                made_by: asker.clone(),
                made_at: now,
                used_by: None,
                used: Vec::new(),
                way,
            }));
            // A machine of the account that relays on a network takes one
            // joining there that reaches no further (`world-network.md`,
            // 替局域网里的机器连中枢).
            let relays = store
                .book
                .directory
                .machines()
                .filter(|member| member.home.as_ref() == Some(account))
                .flat_map(|member| member.relay.iter().copied())
                .take(TOKEN_RELAYS)
                .collect();
            let token =
                Token { addresses: store.hub.public.clone(), relays, cert: hub.pin, hub: store.hub.id.clone(), secret };
            Ok(Told::Token { text: token.to_text() })
        }
        Change::PasswordStart { target, request } => {
            if target != *account {
                need_super()?;
            }
            if store.book.directory.account(&target).is_none() {
                return Err(format!("there is no account {target}"));
            }
            hub.secrets.register_start(&target, &request).map(|response| Told::RegisterResponse { response })
        }
        Change::PasswordFinish { target, upload } => {
            if target != *account {
                need_super()?;
            }
            if store.book.directory.account(&target).is_none() {
                return Err(format!("there is no account {target}"));
            }
            let record = HubSecrets::register_finish(&upload)?;
            Arc::make_mut(&mut store.book.passwords).insert(target, Bytes(record));
            Ok(Told::Done)
        }
        Change::OpenAccount { name, visitor } => {
            need_super()?;
            if store.book.directory.account(&name).is_some() {
                return Err(format!("the account {name} exists already"));
            }
            store.book.directory.accounts.push(Arc::new(Account {
                name,
                level: if visitor { Level::Visitor } else { Level::Member },
                locked: false,
                opened: Timestamp::now(),
                collab: None,
                history: false,
                profile: None,
                promotion: false,
            }));
            Ok(Told::Done)
        }
        Change::SetRole { name, visitor } => {
            need_super()?;
            set_role(store, &name, visitor)?;
            Ok(Told::Done)
        }
        Change::AcceptRole { accept } => {
            let found = store
                .book
                .directory
                .accounts
                .iter_mut()
                .find(|found| found.name == *account)
                .map(Arc::make_mut)
                .expect("checked");
            if !found.promotion {
                return Err(format!("the account {account} was not made a member"));
            }
            found.promotion = false;
            if accept {
                found.level = Level::Member;
            }
            Ok(Told::Done)
        }
        Change::RevokeToken { token } => {
            let record = store.book.tokens.iter_mut().find(|record| record.key == token).map(Arc::make_mut);
            let record = record.ok_or("the hub knows no such token")?;
            if record.account != *account && !super_ {
                return Err(format!("the token was made for the account {}", record.account));
            }
            record.revoked = true;
            let now = Timestamp::now();
            store.book.tokens.retain(|record| !record.spent(now));
            Ok(Told::Done)
        }
        Change::SetAccount { name, locked } => {
            need_super()?;
            let directory = &mut store.book.directory;
            let found = directory.accounts.iter_mut().find(|found| found.name == name).map(Arc::make_mut);
            let found = found.ok_or_else(|| format!("there is no account {name}"))?;
            if locked && found.level == Level::Super {
                return Err(format!(
                    "{name} is the hub's super administrator and cannot be locked; hand that to another account first"
                ));
            }
            found.locked = locked;
            Ok(Told::Done)
        }
        Change::Transfer { to } => {
            need_super()?;
            let directory = &mut store.book.directory;
            if to == *account {
                return Err(format!("{to} is the hub's super administrator already"));
            }
            let target = directory.account(&to).ok_or_else(|| format!("there is no account {to}"))?;
            if target.locked {
                return Err(format!("the account {to} is locked"));
            }
            if target.level == Level::Visitor {
                return Err(format!("{to} is a visitor; only a member becomes the super administrator"));
            }
            for found in &mut directory.accounts {
                if found.name == to {
                    Arc::make_mut(found).level = Level::Super;
                } else if found.name == *account {
                    Arc::make_mut(found).level = Level::Member;
                }
            }
            Ok(Told::Done)
        }
        Change::DeleteAccount { name, opened } => {
            need_super()?;
            delete_account(store, &name, opened, account, ended)?;
            Ok(Told::Done)
        }
        Change::Settings { self_registration } => {
            need_super()?;
            store.hub.self_registration = self_registration;
            store.save_hub().map_err(|error| format!("the hub could not keep its settings: {error}"))?;
            Ok(Told::Done)
        }
        // Takes effect when the hub next starts (design §17 (b)).
        Change::AssetSeal { at_start } => {
            need_super()?;
            store.hub.asset_seal_at_start = at_start;
            store.save_hub().map_err(|error| format!("the hub could not keep its settings: {error}"))?;
            Ok(Told::Done)
        }
        // Paced from now on (`crate::data::pace`), as `change_checked` tells
        // the hub's pace once it is kept.
        Change::BackgroundRate { rate } => {
            need_super()?;
            store.hub.background_rate = rate.filter(|rate| *rate > 0);
            store.save_hub().map_err(|error| format!("the hub could not keep its settings: {error}"))?;
            Ok(Told::Done)
        }
        // Opened by `made`, which holds the seal, once this is written.
        Change::OpenAssets => {
            need_super()?;
            Ok(Told::Done)
        }
        Change::Updates { policy } => {
            need_super()?;
            if let Some(minimum) = &policy.minimum
                && fastctx_types::update::release(minimum).is_none()
            {
                return Err(format!("{minimum} is not a version a release can have"));
            }
            // The ceiling on intake, the rollout and the versions withdrawn
            // are their own changes: an interface that sets the rest, an
            // earlier release's among them, knows nothing of them.
            let intake = store.hub.updates.intake;
            let channel = store.hub.updates.channel;
            let rollout = store.hub.updates.rollout.clone();
            let withdrawn = store.hub.updates.withdrawn.clone();
            store.hub.updates = fastctx_types::update::Policy { intake, channel, rollout, withdrawn, ..policy };
            store.save_hub().map_err(|error| format!("the hub could not keep its settings: {error}"))?;
            Ok(Told::Done)
        }
        Change::Rollout { rollout, withdrawn } => {
            need_super()?;
            if let Some(rollout) = &rollout {
                if fastctx_types::update::release(&rollout.version).is_none() {
                    return Err(format!("{} is not a version a release can have", rollout.version));
                }
                if rollout.share > 100 {
                    return Err("the share is in hundredths, at most 100".into());
                }
            }
            if let Some(version) = withdrawn.iter().find(|version| fastctx_types::update::release(version).is_none()) {
                return Err(format!("{version} is not a version a release can have"));
            }
            store.hub.updates.rollout = rollout;
            store.hub.updates.withdrawn = withdrawn;
            store.save_hub().map_err(|error| format!("the hub could not keep its settings: {error}"))?;
            Ok(Told::Done)
        }
        Change::Intake { rate } => {
            need_super()?;
            let range = fastctx_types::update::INTAKE_RANGE;
            if rate.is_some_and(|rate| !range.contains(&rate)) {
                return Err(format!(
                    "the hub takes packages in at {} to {} bytes a second",
                    range.start(),
                    range.end()
                ));
            }
            store.hub.updates.intake = rate;
            store.save_hub().map_err(|error| format!("the hub could not keep its settings: {error}"))?;
            Ok(Told::Done)
        }
        // Who may manage a machine may have it update once it is back:
        // holders, and the super administrator but for a visitor's
        // (`world-upgrade.md`, 谁来更新). The update is kept until the
        // machine runs that release or a newer one (`crate::updates`).
        Change::UpdateDue { machine, version, batch } => {
            own_machine(&store.book.directory, account, super_, &machine)?;
            if let Some(version) = &version
                && fastctx_types::update::release(version).is_none()
            {
                return Err(format!("{version} is not a version a release can have"));
            }
            let key = store.book.directory.member(&machine).expect("own_machine found it").key;
            let directory = &store.book.directory;
            if let Some(batch) = &batch
                && (batch.is_empty()
                    || batch.len() > 64
                    || !batch.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
            {
                return Err(
                    "an update batch needs an identifier of at most 64 letters, digits, hyphens or underscores".into(),
                );
            }
            let directory = directory.clone();
            store.hub.due.retain(|kept| {
                let replaces = kept.key == key && (version.is_some() || batch.is_none() || kept.batch == batch);
                !replaces && directory.by_key(&kept.key).is_some()
            });
            if let Some(version) = version {
                let manifest = hub.updates.lock().manifest(&version);
                let problem = manifest.is_none().then(|| fastctx_types::update::Problem {
                    reason: fastctx_types::update::FailureReason::Other,
                    why: format!("the manifest of {version} is not available yet"),
                });
                let due = fastctx_types::update::Due {
                    version,
                    by: account.clone(),
                    at: Timestamp::now(),
                    manifest,
                    problem,
                };
                store.hub.due.push(Arc::new(crate::store::DueFor { key, due, batch }));
            }
            store.save_hub().map_err(|error| format!("the hub could not keep the update: {error}"))?;
            Ok(Told::Done)
        }
        // The network ends: every machine and device is taken off it, told
        // now or as it next comes that the network is gone; no code lets
        // anything in, and the hub lets nobody in again
        // (`world-network.md`, 解散网络).
        Change::Dissolve { name } => {
            need_super()?;
            if name != store.hub.name {
                return Err(format!("the network is called {}, not {name}", store.hub.name));
            }
            let members: Vec<(MachineName, PublicKey)> =
                store.book.directory.members.iter().map(|member| (member.name.clone(), member.key)).collect();
            for (member, _) in &members {
                remove_member(store, member, Some(account), "the network was dissolved", true, None, ended)?;
            }
            store.book.tokens.clear();
            let untold = members.into_iter().map(|(_, key)| key).collect();
            store.hub.dissolved = Some(crate::store::Dissolved { by: account.clone(), at: Timestamp::now(), untold });
            store
                .save_hub()
                .map_err(|error| format!("the hub could not keep that its network is dissolved: {error}"))?;
            Ok(Told::Done)
        }
        Change::OpenProject { town, name, shared_on } => {
            let book = &mut store.book;
            if let Some(machine) = &shared_on {
                book.directory
                    .authorize(account, fastctx_net::authorization::Action::Work(machine))
                    .map_err(|error| error.to_string())?;
            }
            if book.directory.project(&town).is_some() || book.archived.iter().any(|project| project.town == town) {
                return Err(format!("the project {town} exists already"));
            }
            if book.directory.projects.iter().chain(&book.archived).any(|project| project.name == name) {
                return Err(format!("a project named {name} exists on this hub already"));
            }
            book.directory.projects.push(Arc::new(Project {
                town,
                name,
                owner: account.clone(),
                granted: Default::default(),
                shared_on,
                frozen: Default::default(),
            }));
            Ok(Told::Done)
        }
        Change::ShareProject { town, with, shared } => {
            let directory = &mut store.book.directory;
            if directory.account(&with).is_none() {
                return Err(format!("there is no account {with}"));
            }
            let at = directory.projects.iter().position(|project| project.town == town);
            let at = at.ok_or_else(|| format!("there is no project {town}"))?;
            // A project is its owners' to share, the super administrator's
            // no more than anyone's (`world-network.md`, 项目也照同一个规矩).
            disposes(directory, account, &directory.projects[at], true)?;
            let project = Arc::make_mut(&mut directory.projects[at]);
            if shared {
                project.granted.insert(with);
            } else {
                project.granted.remove(&with);
            }
            Ok(Told::Done)
        }
        Change::MoveProject { town, to } => {
            let book = &mut store.book;
            if book.directory.account(&to).is_none() {
                return Err(format!("there is no account {to}"));
            }
            if let Some(position) = book.archived.iter().position(|project| project.town == town) {
                // Archived with a deleted account, a project is the super
                // administrator's to hand on.
                need_super()?;
                let mut project = book.archived.remove(position);
                Arc::make_mut(&mut project).owner = to;
                book.directory.projects.push(project);
            } else {
                let at = book.directory.projects.iter().position(|project| project.town == town);
                let at = at.ok_or_else(|| format!("there is no project {town}"))?;
                disposes(&book.directory, account, &book.directory.projects[at], true)?;
                let project = Arc::make_mut(&mut book.directory.projects[at]);
                project.granted.remove(&to);
                project.owner = to;
            }
            Ok(Told::Done)
        }
        Change::Relay { machine, at } => {
            let directory = &mut store.book.directory;
            held_machine(directory, account, &machine)?;
            let machine = directory.canonical(&machine).clone();
            let member = directory.members.iter_mut().find(|member| member.name == machine).map(Arc::make_mut);
            let member = member.ok_or_else(|| format!("there is no machine named {machine}"))?;
            if !member.is_machine() {
                return Err(format!("{machine} is a device, not a machine; only machines relay"));
            }
            // Holders choose the relay (`world-network.md`, 共享机器与智能体协助).
            // It still carries the owner's machines; the hub checks each one.
            if !at.iter().all(relay_reachable) {
                return Err("a relay is at an address of its network, with a port".to_string());
            }
            let mut addresses = Vec::new();
            for address in at {
                if !addresses.contains(&address) {
                    addresses.push(address);
                }
            }
            if addresses.len() > RELAY_ADDRESSES {
                return Err(format!("a relay is at {RELAY_ADDRESSES} addresses at most"));
            }
            member.relay = addresses;
            Ok(Told::Done)
        }
        Change::DeleteProject { town } => {
            let projects = &mut store.book.directory.projects;
            let position = projects.iter().position(|project| project.town == town);
            let position = position.ok_or_else(|| format!("there is no project {town}"))?;
            disposes(&store.book.directory, account, &store.book.directory.projects[position], false)?;
            let projects = &mut store.book.directory.projects;
            // Its ledger goes once the directory without it is kept
            // (`change`).
            let project = Project::clone(&projects[position]);
            crate::project_deletions::begin(store, project)?;
            store.book.directory.projects.remove(position);
            Ok(Told::Done)
        }
    }
}

/// Whether `asker` may make a change as `account`: a device logged in to
/// it; a machine acting for it opens projects for it. A managed machine,
/// logged in to nothing, makes none, leaving among them: its owner takes it
/// off (`world-network.md`, 受管机器).
/// The addresses one machine relays at, at most.
const RELAY_ADDRESSES: usize = 8;

/// The relays a join code carries, at most: a code names 255 addresses at
/// most, and a machine joining tries each in turn.
const TOKEN_RELAYS: usize = 16;

pub(crate) fn history(store: &mut Store, account: &AccountName, on: bool) -> Result<Told, String> {
    let at = *store.indexed().accounts_named(account).first().expect("checked");
    Arc::make_mut(&mut store.book.directory.accounts[at]).history = on;
    Ok(Told::Done)
}

/// Whether another machine on a network may reach a relay at `address`: an
/// address of one of its cards, with a port, not one only the relay itself
/// reaches or that names no one machine. An IPv6 link-local address is the
/// relay's own card's, which a machine elsewhere names by its own.
fn relay_reachable(address: &std::net::SocketAddr) -> bool {
    let ip = match address.ip() {
        std::net::IpAddr::V6(ip) => ip.to_ipv4_mapped().map_or(std::net::IpAddr::V6(ip), std::net::IpAddr::V4),
        ip => ip,
    };
    let names_one = match ip {
        std::net::IpAddr::V4(ip) => !ip.is_broadcast() && !ip.is_multicast(),
        std::net::IpAddr::V6(ip) => !ip.is_multicast() && !ip.is_unicast_link_local(),
    };
    address.port() != 0 && !ip.is_unspecified() && !ip.is_loopback() && names_one
}

fn may_change(
    directory: &fastctx_net::directory_index::Indexed<'_>,
    change: &Change,
    asker: &MachineName,
    account: &AccountName,
) -> bool {
    match change {
        Change::OpenProject { .. } | Change::Profile { .. } | Change::Subagents { .. } => {
            directory.may_act_for(account, asker)
        }
        _ => directory.logged_in(asker, account),
    }
}

/// Makes `name` a visitor, at once: what it shared and let assist is
/// taken back, and it shares anew what it chooses to as a visitor. Or offers to
/// make it a member, which it becomes once it agrees: a member's machines
/// are the super administrator's to use, and that is not put on anyone
/// unasked (`world-network.md`, 超级管理员管什么).
fn set_role(store: &mut Store, name: &AccountName, visitor: bool) -> Result<(), String> {
    let directory = &mut store.book.directory;
    let found = directory.accounts.iter_mut().find(|found| found.name == *name).map(Arc::make_mut);
    let found = found.ok_or_else(|| format!("there is no account {name}"))?;
    match (found.level, visitor) {
        (Level::Super, _) => Err(format!("{name} is the hub's super administrator; hand that to a member first")),
        (Level::Visitor, true) => {
            found.promotion = false;
            Ok(())
        }
        (Level::Member, false) => Err(format!("{name} is a member already")),
        (Level::Visitor, false) => {
            found.promotion = true;
            Ok(())
        }
        (Level::Member, true) => {
            found.level = Level::Visitor;
            found.promotion = false;
            let machines: Vec<MachineName> = directory
                .members
                .iter()
                .filter(|member| member.home.as_ref() == Some(name))
                .map(|member| member.name.clone())
                .collect();
            directory.shares.retain(|share| !machines.contains(&share.machine));
            directory.assists.retain(|assist| !machines.contains(&assist.machine));
            // Nor does one carry others' connections, nor are its own
            // machines' addresses anyone else's to dial.
            for member in directory
                .members
                .iter_mut()
                .filter(|member| {
                    member.home.as_ref() == Some(name) && !(member.direct.is_empty() && member.relay.is_empty())
                })
                .map(Arc::make_mut)
            {
                member.direct.clear();
                member.relay.clear();
            }
            Ok(())
        }
    }
}

/// Checks management authority; returns the registered owner.
fn own_machine(
    directory: &fastctx_net::directory::Directory,
    account: &AccountName,
    _super: bool,
    machine: &MachineName,
) -> Result<AccountName, String> {
    let member = directory.member(machine).ok_or_else(|| format!("there is no machine {machine}"))?;
    let Some(owner) = member.home.clone() else {
        return Err(format!("{machine} is not registered as a machine"));
    };
    // The super administrator's reach stops at a visitor's machines.
    if !directory.may_update(account, machine) {
        return Err(format!("{machine} is not one of the account {account}'s machines"));
    }
    Ok(owner)
}

fn held_machine(
    directory: &fastctx_net::directory::Directory,
    account: &AccountName,
    machine: &MachineName,
) -> Result<AccountName, String> {
    directory.authorize(account, fastctx_net::authorization::Action::Hold(machine)).map_err(|denial| denial.message)?;
    Ok(directory.member(machine).and_then(|member| member.home.clone()).expect("holder has a machine"))
}

/// Renames a machine the account manages to `to`
/// (`world-network.md`, 机器的名字). The names it
/// had keep naming it, so nothing written under one is lost: a letter
/// waiting, another machine's records, a script. It takes the new name the
/// next time it connects: a session open now ends, and it connects again at
/// once; one away takes it when it is back. A machine whose release would
/// not take a name it did not ask for is not renamed.
fn rename(
    store: &mut Store,
    account: &AccountName,
    super_: bool,
    machine: &MachineName,
    to: &MachineName,
    ended: &mut Vec<(MachineName, Refusal)>,
) -> Result<(), String> {
    let directory = &store.book.directory;
    own_machine(directory, account, super_, machine)?;
    let member = directory.member(machine).expect("own_machine found it");
    if member.name.as_str() == to.as_str() {
        return Err(format!("{machine} is called {to} already"));
    }
    if let Some(taken) = crate::login::name_taken(directory, to, Some(&member.key)) {
        return Err(taken);
    }
    if let Some(reason) = crate::login::unread(store, to, Some(&member.key)) {
        return Err(reason);
    }
    let old = member.name.clone();
    if !store.metadata().letters.get(&old).is_some_and(|letters| letters.renames) {
        return Err(format!(
            "{old} has not connected with a release of fastctx that takes a new name; update fastctx there and let it connect first"
        ));
    }
    store.book.directory.rename(&old, to);
    ended.push((old, Refusal::Renamed { to: to.clone() }));
    Ok(())
}

/// The dollars of a percent of the World's default week, $3,000.
const DEFAULT_WEEK_PER_PERCENT: u64 = 30_000_000;

/// What one who manages a login with its owner changes of it: the share of
/// the login's week of an account it assists already, their own among them
/// (`usage-assist-limits` 2026-11-19: 共管只能改现有的人的份额百分比). The
/// deadline, the other limits and who manages stay as its owner set them; no
/// one is added and no assistance ended. None when `account` manages no such
/// login, and is then no more than anyone who does not hold the machine.
pub(crate) fn set_share(
    directory: &mut fastctx_net::directory::Directory,
    account: &AccountName,
    (machine, agent, home): (&MachineName, &fastctx_types::AgentName, Option<&std::path::Path>),
    to: &AccountName,
    assisting: bool,
    share: Option<u8>,
) -> Option<Result<(), String>> {
    let machine = directory.canonical(machine).clone();
    let now = Timestamp::now();
    let assists = |assist: &Assist, account: &AccountName| {
        assist.machine == machine && assist.account == *account && assist.is(agent, home)
    };
    if !directory.assists.iter().any(|own| assists(own, account) && own.live(now) && own.manages()) {
        return None;
    }
    // A visitor gives nothing (`net-sharing-and-assist`).
    let visitor = directory.is_visitor(account);
    // What a node that knows no shares holds to, as the login's owner gave
    // it: the dollars of a percent on another assistance of the login, or
    // of the World's default week; never what the one who manages sends.
    let per_percent = directory
        .assists
        .iter()
        .filter(|kept| kept.machine == machine && kept.is(agent, home))
        .find_map(|kept| Some(kept.weekly?.0 / u64::from(kept.share?)))
        .unwrap_or(DEFAULT_WEEK_PER_PERCENT);
    let set = (|| {
        if visitor {
            return Err(fastctx_types::sharing::VISITOR_GIVES_NOTHING.to_string());
        }
        if !assisting {
            return Err(format!("only the holder of {machine} ends an assistance of its logins"));
        }
        let Some(at) = directory.assists.iter().position(|kept| assists(kept, to)) else {
            return Err(format!(
                "the login does not assist {to}, and only the holder of {machine} has it assist another"
            ));
        };
        let codex = agent.as_str() == "codex";
        // Codex owners send zero to explicitly remove a limit. As on Claude,
        // a co-manager may remove only their own.
        let share = if codex && share == Some(0) { None } else { share };
        match share {
            Some(share) if share == 0 || share > 100 => {
                return Err("the share of the login's week is a percent from 1 to 100".to_string());
            }
            // No share is no limit, which one who manages takes for
            // themselves alone.
            None if to != account => {
                return Err(format!("give {to} a share of the login's week, a percent from 1 to 100"));
            }
            _ => {}
        }
        let kept = &directory.assists[at];
        // What the account was taken for stays, whatever limit it has now.
        let assist = Assist {
            share,
            weekly: share
                .filter(|_| !codex)
                .map(|share| fastctx_types::usage::Usd(per_percent.saturating_mul(u64::from(share)))),
            manages: Some(kept.manages()),
            ..Assist::clone(kept)
        };
        directory.assists[at] = Arc::new(assist);
        Ok(())
    })();
    Some(set)
}

/// Checks `to` is an account other than `owner`, whose machine `machine` is:
/// within one account nothing is shared and no agent assists.
fn other_account(
    directory: &fastctx_net::directory::Directory,
    owner: &AccountName,
    to: &AccountName,
    machine: &MachineName,
) -> Result<(), String> {
    if directory.account(to).is_none() {
        return Err(format!("there is no account {to}"));
    }
    if to == owner {
        return Err(format!("{machine} is the account {to}'s own"));
    }
    Ok(())
}

/// Takes `account` off the member `name`. Logging out of the account it is
/// registered under unregisters it too; with no login left, it leaves the
/// hub.
fn log_out(
    store: &mut Store,
    name: &MachineName,
    account: &AccountName,
    by: Option<&AccountName>,
    reason: &str,
    ended: &mut Vec<(MachineName, Refusal)>,
) -> Result<(), String> {
    let directory = &mut store.book.directory;
    let holders = holders_of(directory, name);
    let member = directory.members.iter_mut().find(|member| member.name == *name).map(Arc::make_mut);
    let member = member.ok_or_else(|| format!("there is no member {name}"))?;
    member.logins.remove(account);
    let unregistered = member.home.as_ref() == Some(account);
    if unregistered {
        member.home = None;
        member.direct.clear();
        member.relay.clear();
    }
    let left = member.logins.is_empty();
    let key = member.key;
    if unregistered {
        forget_machine(directory, name, &holders);
        store.hub.due.retain(|due| due.key != key);
        store.hub.package_targets.remove(&key);
        store.save_hub().map_err(|e| format!("removing update arrangements: {e}"))?;
    }
    if left {
        remove_member(store, name, by, reason, false, None, ended)?;
    }
    Ok(())
}

/// Whether `account` disposes of `project` as its owner does: its owner, or
/// a co-owner — for one opened on a machine shared whole, any account that
/// holds that machine now, or held it as it left the network (§6.2,
/// `net-project-sharing` 2026-10-31, the user 2026-11-14). A visitor
/// among the co-owners gives nothing: it neither shares the project on nor
/// hands it over.
pub(crate) fn disposes(
    directory: &fastctx_net::directory::Directory,
    account: &AccountName,
    project: &Project,
    gives: bool,
) -> Result<(), String> {
    if project.owner == *account {
        return Ok(());
    }
    let holds = project.frozen.contains(account)
        || project.shared_on.as_ref().is_some_and(|machine| {
            directory.authorize(account, fastctx_net::authorization::Action::Hold(machine)).is_ok()
        });
    if holds && !(gives && directory.is_visitor(account)) {
        return Ok(());
    }
    Err(format!("the project {} is the account {}'s", project.name, project.owner))
}

/// The accounts that hold the machine `name` now — its owner and those it
/// is shared with whole, the shares in force — as the directory keeps them,
/// an account locked for now among them: a lock withholds what it may do,
/// not what it holds.
fn holders_of(directory: &fastctx_net::directory::Directory, name: &MachineName) -> Vec<AccountName> {
    let Some(member) = directory.member(name) else { return Vec::new() };
    let Some(owner) = member.home.as_ref() else { return Vec::new() };
    let mut holders = vec![owner.clone()];
    // A visitor's machine is held by its owner alone (`authorization`, Hold).
    if !directory.is_visitor(owner) {
        for share in directory.shares.iter().filter(|share| share.machine == member.name && share.active()) {
            if !holders.contains(&share.account) {
                holders.push(share.account.clone());
            }
        }
    }
    holders
}

/// What was shared of `name`, the assistance of its agents, and what it
/// acted for go with it as a machine; `holders` held it until now.
fn forget_machine(directory: &mut fastctx_net::directory::Directory, name: &MachineName, holders: &[AccountName]) {
    directory.shares.retain(|share| share.machine != *name);
    directory.assists.retain(|assist| assist.machine != *name);
    directory.plans.retain(|plan| plan.machine != *name);
    directory.acting.retain(|acting| acting.machine != *name);
    // A project opened there was its holders'. With the machine gone from
    // them, those who held it then stay its co-owners, frozen as they were
    // as a body's members are (§6.2) — reading, writing and disposing of it
    // as before — and no later holder of the name or the machine inherits
    // it.
    for project in &mut directory.projects {
        if project.shared_on.as_ref() == Some(name) {
            let project = Arc::make_mut(project);
            project.shared_on = None;
            let owner = project.owner.clone();
            project.frozen.extend(holders.iter().filter(|account| **account != owner).cloned());
        }
    }
}

/// Takes the member `name` off the hub: its logins, what was shared of it,
/// the assistance of its agents and what it acted for go, its key is
/// remembered as removed, and its session ends.
#[allow(clippy::too_many_arguments)]
fn remove_member(
    store: &mut Store,
    name: &MachineName,
    by: Option<&AccountName>,
    reason: &str,
    dissolved: bool,
    then: Option<fastctx_types::uninstall::Then>,
    ended: &mut Vec<(MachineName, Refusal)>,
) -> Result<(), String> {
    let directory = &mut store.book.directory;
    let holders = holders_of(directory, name);
    let position = directory.members.iter().position(|member| member.name == *name);
    let member = directory.members.remove(position.ok_or_else(|| format!("there is no member {name}"))?);
    forget_machine(directory, name, &holders);
    store.hub.due.retain(|due| due.key != member.key);
    store.hub.package_targets.remove(&member.key);
    store.save_hub().map_err(|e| format!("removing update arrangements: {e}"))?;
    let at = Timestamp::now();
    store.book.removed.retain(|removed| removed.key != member.key);
    store.book.removed.push(Arc::new(Removed {
        key: member.key,
        name: name.clone(),
        by: by.cloned(),
        at,
        reason: reason.to_string(),
        dissolved,
        home: member.home.clone(),
        then,
        left: None,
    }));
    // Its letters go once the change is kept (`made`).
    let refusal = Refusal::Removed { by: by.cloned(), at, reason: reason.to_string(), dissolved, then };
    ended.push((name.clone(), refusal));
    Ok(())
}

/// Checks `account` may have `member` uninstall Fastctx as it is taken off
/// (`world-network.md`, 移出网络与卸载): a held machine, or a managed
/// machine the super administrator may manage; never one an
/// application carries Fastctx on, managed or not, which whoever sits at it
/// uninstalls once it is off, nor the machine that runs this hub.
fn may_uninstall(
    hub: &Hub,
    store: &crate::store::Snapshot,
    member: &fastctx_net::directory::Member,
    account: &AccountName,
    super_: bool,
) -> Result<(), String> {
    let name = &member.name;
    let directory = &store.book.directory;
    if !(directory.holds(account, name) || (super_ && member.managed && directory.may_update(account, name))) {
        return Err(fastctx_types::sharing::HOLDER_REQUIRED.into());
    }
    let running = crate::updates::running_of(hub, &member.key);
    if crate::hub_machine::protected(hub, store, name) {
        return Err(format!("{name} runs this network's hub: move the hub elsewhere or dissolve the network first"));
    }
    if running.as_ref().is_some_and(|running| running.app.is_some()) {
        return Err(format!(
            "Fastctx on {name} is an application: whoever sits at it uninstalls it there once it is off the network"
        ));
    }
    Ok(())
}

/// A machine taken off, with its key `key`, says what it could not do of
/// the uninstall it was asked: kept on its removal, and in the machine log
/// once for each thing it says.
pub(crate) fn left(hub: &Hub, key: &PublicKey, left: &str) {
    let mut store = hub.edit_store();
    let Some(removed) = store.book.removed.iter_mut().rev().find(|removed| removed.key == *key).map(Arc::make_mut)
    else {
        return;
    };
    if removed.left.as_deref() == Some(left) {
        return;
    }
    removed.left = Some(left.to_string());
    let action = fastctx_types::machine_log::Action::UninstallLeft {
        name: removed.name.clone(),
        left: left.to_string(),
        by: removed.by.clone(),
        home: removed.home.clone(),
    };
    let actor = Actor { account: None, authenticated: true, member: None, peer: None };
    let directory = store.book.directory.clone();
    match crate::machine_log::keep(&mut store, &directory, actor, action, Outcome::Done) {
        Ok(()) => hub.machine_log_changed.notify_one(),
        Err(error) => hub.log.line(format_args!("{error}")),
    }
}

/// Deletes `name`: its machines leave the hub, its logins and what it
/// shared and was shared, and the assistance it gave and was given go, its
/// projects are archived whole.
/// The super administrator is not deleted: it hands that on first.
fn delete_account(
    store: &mut Store,
    name: &AccountName,
    opened: Option<jiff::Timestamp>,
    by: &AccountName,
    ended: &mut Vec<(MachineName, Refusal)>,
) -> Result<(), String> {
    let directory = &store.book.directory;
    let found = directory.account(name).ok_or_else(|| format!("there is no account {name}"))?;
    if found.level == Level::Super {
        return Err(format!(
            "{name} is the hub's super administrator and cannot be deleted; hand that to another account first"
        ));
    }
    // The account asked for, as it was opened: one opened again under its
    // name since is another, and an asking that does not say which, as
    // work kept from before this was, is not done (codex-d515b194).
    let Some(opened) = opened else {
        return Err(format!(
            "the deletion of {name} does not say which account of the name it was asked for: nothing was done; update the client and ask again"
        ));
    };
    {
        if opened != found.opened {
            return Err(format!("the account {name} was opened again since its deletion was asked: nothing was done"));
        }
        // Each assistance it was given is ended for good, in this commit:
        // what was born under it is deleted where it lives (`purges`,
        // design-forget-account-v2.md F4a). The assistance its own machines
        // gave others goes with them, ended only.
        // Those that may keep copies of what goes, as they are now, before
        // its logins are taken away (codex-d515b194).
        let directory = &store.book.directory;
        let audience: std::collections::BTreeSet<_> = crate::forget::accounts::audience(store, name)
            .iter()
            .filter_map(|machine| directory.member(machine).map(|member| member.key))
            .collect();
        let given: Vec<_> = directory
            .assists
            .iter()
            .filter(|assist| assist.account == *name && assist.grants().next().is_some())
            .cloned()
            .collect();
        for assist in given {
            crate::purges::begin(
                store,
                crate::purges::Ended {
                    grants: assist.grants().cloned().collect(),
                    machine: assist.machine.clone(),
                    account: assist.account.clone(),
                    agent: assist.agent.clone(),
                    home: assist.home.clone(),
                    by: Some(by.clone()),
                    audience: audience.clone(),
                },
            )?;
        }
    }
    // Who may keep something done for it, read before its logins, shares
    // and assistances go: they let go of it once it is gone.
    let forgetting = crate::forget::accounts::audience(store, name);
    let directory = &store.book.directory;
    // A project it owned on a machine shared whole is its co-owners': it
    // passes to another that holds that machine now, or held it as it left,
    // one that may give before a visitor and one not locked before one
    // that is, and is archived only with none left (§6.2).
    let heirs: std::collections::BTreeMap<fastctx_types::access::TownId, AccountName> = directory
        .projects
        .iter()
        .filter(|project| project.owner == *name)
        .filter_map(|project| {
            let holding = project.shared_on.as_ref().map(|machine| holders_of(directory, machine)).unwrap_or_default();
            let co_owners: Vec<AccountName> = holding
                .into_iter()
                .chain(project.frozen.iter().cloned())
                .filter(|account| account != name && directory.account(account).is_some())
                .collect();
            let rank = |account: &AccountName| {
                (directory.is_visitor(account), directory.account(account).is_some_and(|found| found.locked))
            };
            let heir = co_owners.iter().min_by_key(|account| rank(account))?.clone();
            Some((project.town.clone(), heir))
        })
        .collect();
    let reason = format!("the account {name} was deleted");
    let machines: Vec<MachineName> = directory
        .members
        .iter()
        .filter(|member| member.home.as_ref() == Some(name))
        .map(|member| member.name.clone())
        .collect();
    for machine in machines {
        remove_member(store, &machine, Some(by), &reason, false, None, ended)?;
    }
    let logged: Vec<MachineName> = store
        .book
        .directory
        .members
        .iter()
        .filter(|member| member.logins.contains(name))
        .map(|member| member.name.clone())
        .collect();
    for member in logged {
        log_out(store, &member, name, Some(by), &reason, ended)?;
    }
    crate::forget::accounts::keep(store, name.clone(), forgetting);
    let book = &mut store.book;
    book.directory.accounts.retain(|account| account.name != *name);
    book.directory.shares.retain(|share| share.account != *name);
    book.directory.assists.retain(|assist| assist.account != *name);
    book.directory.acting.retain(|acting| acting.account != *name);
    let (archived, kept): (Vec<Arc<Project>>, Vec<Arc<Project>>) = std::mem::take(&mut book.directory.projects)
        .into_iter()
        .partition(|project| project.owner == *name && !heirs.contains_key(&project.town));
    book.directory.projects = kept;
    for project in book.directory.projects.iter_mut().filter(|project| project.owner == *name) {
        if let Some(heir) = heirs.get(&project.town) {
            let project = Arc::make_mut(project);
            project.granted.remove(heir);
            project.frozen.remove(heir);
            project.owner = heir.clone();
        }
    }
    for project in book.directory.projects.iter_mut().filter(|project| project.frozen.contains(name)) {
        Arc::make_mut(project).frozen.remove(name);
    }
    for project in book.directory.projects.iter_mut().filter(|project| project.granted.contains(name)) {
        Arc::make_mut(project).granted.remove(name);
    }
    book.archived.extend(archived);
    if book.passwords.contains_key(name) {
        Arc::make_mut(&mut book.passwords).remove(name);
    }
    book.tokens.retain(|token| token.account != *name);
    Ok(())
}
