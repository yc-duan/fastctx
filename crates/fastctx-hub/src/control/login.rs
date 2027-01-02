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
        remember(&mut store, &message.from, to, account, agent, home)?;
    }
    hub.log.line(format_args!("{to} acts for {account} from now on: it used an agent there"));
    hub.changed();
    Ok(())
}

/// The caller's own device is sending to a guest conversation that
/// changed hosts. The same authorization and machine log as an Open,
/// but never triggered by the transfer operator or a roster refresh.
pub(super) fn resume(
    hub: &Hub,
    origin: &crate::origin::Origin,
    generation: u64,
    account: &fastctx_types::AccountName,
    address: &fastctx_types::Address,
) -> Result<fastctx_net::wire::Told, String> {
    use fastctx_net::wire::Told;
    let to = &address.machine;
    let mut store = hub.edit_store();
    let directory = &store.book.directory;
    origin.check(directory)?;
    if !directory.logged_in(&origin.name, account) {
        return Err("only a signed-in device can use this conversation".into());
    }
    if directory.may_act_for(account, to) {
        return Ok(Told::Done);
    }
    let member = directory.member(to).ok_or("missing destination")?;
    if member.managed || member.name != *to || member.home.is_none() {
        return Err("the destination is not a workbench computer".into());
    }
    {
        let sessions = hub.sessions();
        if !sessions.get(&origin.name).is_some_and(|s| s.generation == generation && s.key == origin.key)
            || !sessions.get(to).is_some_and(|s| s.key == member.key && s.codex_budgets)
        {
            return Err("reconnect both computers before using the transferred login".into());
        }
    }
    let opened = directory.account(account).ok_or("unknown account")?.opened;
    let room = hub
        .account_records
        .owners
        .lock()
        .of_record(account, opened, fastctx_types::owned_records::KIND, address.resident.as_str())
        .cloned()
        .ok_or("the conversation is not registered")?;
    if room.previous.is_empty()
        || room.address != *address
        || room.shared_on.is_some()
        || room.birth.generation.is_some_and(|g| g != opened)
        || crate::purges::deleting(&store.book.purges, account, opened, address.resident.as_str())
    {
        return Err("the registered conversation changed".into());
    }
    let agent = address.resident.agent();
    let arrival = room.arrival.ok_or("the conversation has no approved handoff")?;
    if arrival.file_parent.is_some() {
        return Err("a file reference is not a workbench handoff".into());
    }
    let (device, operation) = (arrival.device, arrival.operation);
    if device != fastctx_net::storage::id(member) || !fastctx_net::login_transfer::valid_operation(&operation) {
        return Err("the receiving computer has changed".into());
    }
    let expected = std::path::Path::new("local-homes").join(format!("{agent}-{operation}"));
    let found = directory
        .assisting(account, to)
        .find(|row| row.agent == agent && row.home.as_ref().is_some_and(|p| p.ends_with(&expected)))
        .ok_or("the transferred login is not assisting this account")?;
    let home = found.home.clone();
    directory
        .authorize(
            account,
            fastctx_net::authorization::Action::Login { machine: to, agent: Some(&agent), home: home.as_deref() },
        )
        .map_err(|e| e.to_string())?;
    remember(&mut store, &origin.name, to, account, agent, home)?;
    drop(store);
    hub.changed();
    Ok(Told::Done)
}

fn remember(
    store: &mut crate::store::Store,
    caller: &fastctx_types::MachineName,
    to: &fastctx_types::MachineName,
    account: &fastctx_types::AccountName,
    agent: AgentName,
    home: Option<std::path::PathBuf>,
) -> Result<(), String> {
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
        member: Some(caller.clone()),
        peer: None,
    };
    let action = fastctx_types::machine_log::Action::AllowActing { machine: to.clone(), agent, home };
    if let Err(reason) =
        crate::machine_log::keep(store, &before.directory, actor, action, fastctx_types::machine_log::Outcome::Done)
    {
        store.book = before;
        return Err(reason);
    }
    Ok(())
}
