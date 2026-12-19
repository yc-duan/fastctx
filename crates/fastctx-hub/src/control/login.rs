//! Admission to a remote login. Only the first use on a machine
//! that does not yet act for the account changes the directory.

use super::{Envelope, Hub, Standing, Timestamp, carried_call};
use fastctx_types::AgentName;

/// Preparing a draft's non-image attachment already works for its account:
/// the host forwards it to that account's storage before a model starts.
fn upload_login(hub: &Hub, message: &Envelope, standing: &Standing) -> Option<(AgentName, Option<std::path::PathBuf>)> {
    use fastctx_types::remote::RemoteCall;
    let target = match carried_call(message)? {
        RemoteCall::Upload { target, file, .. } if !file.media_type.starts_with("image/") => target,
        RemoteCall::ReserveAttachment { origin: Some(_), target, .. } => target,
        _ => return None,
    };
    let agent = match target.conversation_target() {
        fastctx_types::attachments::UploadTarget::New { agent, .. } => agent.clone(),
        fastctx_types::attachments::UploadTarget::Draft { resident, .. } => resident.agent(),
        _ => return None,
    };
    if !matches!(agent.as_str(), "codex" | "claude") {
        return None;
    }
    let store = hub.store();
    let directory = &store.book.directory;
    if directory.rights(&standing.account, &standing.to).hands {
        return Some((agent, None));
    }
    directory
        .assisting(&standing.account, &standing.to)
        .find(|entry| entry.agent == agent)
        .map(|entry| (agent.clone(), entry.home.clone()))
}

/// Checks that a call starting a session may use that agent's login on the
/// machine it goes to, and notes that machine acts for the account from now
/// on when it did not: an agent of another's machine that works for an
/// account has to reach the account's machines, and using it is the
/// account's word for that (`world-network.md`, 一台机器什么时候能代一个
/// 账号访问别的机器). Being shared a machine or assisted by a login does not
/// do it.
pub(super) fn use_agent(
    hub: &Hub,
    message: &Envelope,
    standing: &Standing,
    details: &fastctx_net::call_details::CallDetails,
    original: &crate::store::Snapshot,
    caller_generation: u64,
    target_generation: u64,
) -> Result<(), String> {
    let Some((agent, home)) = details.login.clone().or_else(|| upload_login(hub, message, standing)) else {
        return Ok(());
    };
    let (account, to) = (&standing.account, &standing.to);
    let can_act = |store: &crate::store::Snapshot| -> Result<bool, String> {
        if let Some(why) = standing.lapsed_in(hub, store) {
            return Err(why);
        }
        let directory = store.indexed();
        if directory.member(to).is_some_and(|member| member.managed) {
            return Err(format!("{to} is a managed machine: no conversation lives there"));
        }
        let login =
            fastctx_net::authorization::Action::Login { machine: to, agent: Some(&agent), home: home.as_deref() };
        if directory.authorize(account, login).is_err() {
            let login = home.as_ref().map(|home| home.display().to_string()).unwrap_or_else(|| "default".to_string());
            return Err(format!("the account {account} may not use the {agent} login {login} on {to}"));
        }
        Ok(directory.may_act_for(account, to))
    };
    let same_authority = |store: &crate::store::Snapshot| {
        if original.sequence == store.sequence {
            return true;
        }
        let identity = |snapshot: &crate::store::Snapshot| {
            let directory = snapshot.indexed();
            let opened = directory.account(account)?.opened;
            let caller = directory.member(&standing.from)?.added;
            let target = directory.member(to)?.added;
            let grants = if directory.rights(account, to).hands {
                None
            } else {
                let grant =
                    snapshot.book.directory.assisting(account, to).find(|row| row.is(&agent, home.as_deref()))?;
                Some(grant.grants().cloned().collect::<Vec<_>>())
            };
            Some((opened, caller, target, grants))
        };
        identity(original).is_some_and(|before| identity(store) == Some(before))
    };
    if can_act(original)? {
        let current = hub.store();
        if !same_authority(&current) || (current.sequence != original.sequence && !can_act(&current)?) {
            return Err("access to the login changed before the call was admitted".into());
        }
        return Ok(());
    }
    // The grant or either member may have changed before the writer
    // admitted this first use. Check the entire decision again there.
    {
        let mut store = hub.edit_store();
        {
            let sessions = hub.sessions();
            if sessions
                .get(&standing.from)
                .is_none_or(|s| s.generation != caller_generation || s.key != standing.from_key)
                || sessions.get(to).is_none_or(|s| s.generation != target_generation || s.key != standing.to_key)
            {
                return Err("a party disconnected before the login was admitted".into());
            }
        }
        if !same_authority(&store) {
            return Err("access to the login changed before the call was admitted".into());
        }
        if can_act(&store)? {
            return Ok(());
        }
        let before = store.book.clone();
        // A use kept from an ended assistance gives way to this one.
        store.book.directory.acting.retain(|kept| !(kept.account == *account && kept.machine == *to));
        store.book.directory.acting.push(std::sync::Arc::new(fastctx_net::directory::ActsFor {
            machine: to.clone(),
            account: account.clone(),
            since: Timestamp::now(),
        }));
        let actor = fastctx_types::machine_log::Actor {
            account: Some(account.clone()),
            authenticated: true,
            member: Some(message.from.clone()),
            peer: None,
        };
        let action = fastctx_types::machine_log::Action::AllowActing { machine: to.clone(), agent, home };
        if let Err(reason) = crate::machine_log::keep(
            &mut store,
            &before.directory,
            actor,
            action,
            fastctx_types::machine_log::Outcome::Done,
        ) {
            store.book = before;
            return Err(reason);
        }
    }
    hub.log.line(format_args!("{to} acts for {account} from now on: it used an agent there"));
    hub.changed();
    Ok(())
}
