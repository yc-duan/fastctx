//! Account-wide settings shared by computers and phone clients.
//! A preference can select only a registered device of this account.

use crate::directory::{Directory, Member};
use crate::link::Link;
use fastctx_types::account_records::{Request as RecordRequest, Response};
use fastctx_types::storage::{Answer, Device, Files, KEY, KIND, Policy, Request, View};
use fastctx_types::{AccountName, MachineName};

pub const OLD: &str = "update the hub to use account storage settings";

/// A membership key is never inherited by another machine with a similar name.
pub fn id(member: &Member) -> String {
    device_id(&member.key)
}

pub fn device_id(key: &crate::sign::PublicKey) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key.as_bytes())
}

pub fn owned(member: &Member, account: &AccountName) -> bool {
    !member.managed
        && member.logins.contains(account)
        && (member.home.as_ref() == Some(account) || member.kind == crate::directory::Kind::Phone)
}

pub fn computer<'a>(directory: &'a Directory, account: &AccountName, key: &str) -> Option<&'a Member> {
    directory.machines().find(|m| owned(m, account) && id(m) == key)
}

fn primary<'a>(directory: &'a Directory, account: &AccountName) -> Option<&'a Member> {
    directory
        .machines()
        .filter(|m| owned(m, account))
        .min_by_key(|m| (!m.online, m.direct.is_empty(), m.added, m.name.clone()))
}

/// A user-selected destination remains selected even while it is offline.
pub fn destination(
    directory: &Directory,
    account: &AccountName,
    policy: &Policy,
    sender: &MachineName,
) -> Result<MachineName, String> {
    if policy.files == Files::Sender
        && let Some(here) = directory.member(sender)
        && here.is_machine()
        && owned(here, account)
    {
        return Ok(here.name.clone());
    }
    let chosen = match &policy.computer {
        Some(key) => computer(directory, account, key).ok_or("the selected storage computer is no longer available")?,
        None => primary(directory, account).ok_or("sign in on a computer of this account to store files")?,
    };
    if !chosen.online {
        return Err(format!("the storage computer {} is offline", chosen.name));
    }
    Ok(chosen.name.clone())
}

pub async fn read(link: &Link, account: &AccountName) -> Result<(Option<u64>, Policy), String> {
    if !link.view().storage {
        return Ok((None, Policy::default()));
    }
    let query = RecordRequest::Read { kind: KIND.into(), key: KEY.into() };
    let Response::Read { record } = link.account_records(account, query).await? else {
        return Err("the hub did not return storage preferences".into());
    };
    let version = record.as_ref().map(|r| r.metadata.version);
    let policy = match record.filter(|r| !r.metadata.deleted) {
        Some(r) => serde_json::from_value(r.body).map_err(|e| e.to_string())?,
        None => Policy::default(),
    };
    Ok((version, policy))
}

pub async fn answer(link: &Link, account: &AccountName, request: Request) -> Result<Answer, String> {
    let check_reader = || {
        let view = link.view();
        if !view.logged_in(&view.me, account) {
            return Err("sign in to the account to manage storage".to_string());
        }
        Ok(view)
    };
    let view = check_reader()?;
    let (version, policy) = match request {
        Request::Settings => read(link, account).await?,
        Request::Transfer { transfer } => {
            use fastctx_types::remote::{RemoteCall, RemoteReply};
            let original = files::key(link, account, transfer.id.clone())?;
            let member =
                computer(&view, account, &transfer.computer).ok_or("choose one of this account's storage computers")?;
            if !member.online {
                return Err(format!("the storage computer {} is offline", member.name));
            }
            if !available(link, account, &member.name).await? {
                return Err(format!("update {} to manage files", member.name));
            }
            let call = RemoteCall::TransferFile { transfer, opened: original.opened };
            let result = link
                .call(&member.name, account, call.purpose(), call)
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.message)?;
            return match result {
                RemoteReply::Storage { answer } => Ok(*answer),
                _ => Err("the computer did not confirm the file operation".into()),
            };
        }
        Request::Files { after } => return files::list(link, account, after).await,
        Request::File { id } => {
            let key = files::key(link, account, id)?;
            let (version, file) = files::get(link, &key).await?;
            let view = check_reader()?;
            let entry = version.zip(file).map(|(version, mut file)| {
                if let Some(holder) = computer(&view, account, &file.computer) {
                    file.name = holder.name.clone();
                }
                Box::new(fastctx_types::storage::Entry { version, file })
            });
            return Ok(Answer::Changed { entry });
        }
        Request::Keep { id, expected, kept } => return files::edit(link, account, id, expected, Some(kept)).await,
        Request::Delete { id, expected } => return files::edit(link, account, id, expected, None).await,
        Request::Save { expected, mut policy } => {
            if !view.storage {
                return Err(OLD.into());
            }
            policy.pinned.retain(|_, pins| !pins.is_empty());
            policy.validate()?;
            let query = RecordRequest::Write {
                kind: KIND.into(),
                key: KEY.into(),
                expected,
                body: serde_json::to_value(&policy).map_err(|e| e.to_string())?,
            };
            match link.account_records(account, query).await? {
                Response::Written { metadata } => (Some(metadata.version), policy),
                Response::Conflict { .. } => {
                    return Err("storage preferences changed elsewhere; reload before saving".into());
                }
                _ => return Err("the hub did not confirm storage preferences".into()),
            }
        }
    };
    let view = check_reader()?;
    let mut devices: Vec<_> = view
        .members
        .iter()
        .filter(|m| owned(m, account))
        .map(|m| Device {
            id: id(m),
            name: m.name.clone(),
            here: view.is_me(&m.name),
            online: m.online,
            computer: m.is_machine(),
            direct: !m.direct.is_empty()
                && view.me().is_some_and(|me| !view.direct_withheld(me, m, jiff::Timestamp::now())),
        })
        .collect();
    devices.sort_by(|a, b| (!a.here, !a.online, &a.name).cmp(&(!b.here, !b.online, &b.name)));
    Ok(Answer::Settings {
        view: Box::new(View {
            network: view.hub.clone(),
            hub: link.hub_name(),
            account: account.clone(),
            supported: view.storage,
            version,
            policy,
            devices,
            default_computer: primary(&view, account).map(id),
        }),
    })
}

/// The selected computer and the on-demand connection used to reach it.
/// This does not grant access: each call still checks the current roster.
pub struct UploadRoute {
    pub computer: MachineName,
    _demand: Option<crate::link::Demand>,
}

/// Choose the storage computer before consuming the first byte. On a mixed
/// network keep the earlier upload protocol unless both ends can reserve
/// and commit a managed file. Never silently override a chosen destination.
pub async fn route(
    link: &Link,
    account: &AccountName,
    home: &MachineName,
    preferred: Option<&MachineName>,
) -> Result<Option<UploadRoute>, String> {
    let view = link.view();
    if !view.storage || !view.logged_in(&view.me, account) {
        return Ok(None);
    }
    let (_, policy) = read(link, account).await?;
    let view = link.view();
    let target = match preferred {
        Some(name) if policy.computer.is_none() => {
            let member = view
                .member(name)
                .filter(|m| m.is_machine() && owned(m, account))
                .ok_or_else(|| format!("{name} is not this account's storage computer"))?;
            if !member.online && !view.is_me(name) {
                return Err(format!("the storage computer {name} is offline"));
            }
            member.name.clone()
        }
        _ => destination(&view, account, &policy, &view.me)?,
    };
    // Facts is a short request. Its completion must not close the very
    // connection the following file stream is about to use.
    let demand = link.file_demand(&target);
    for machine in [home, &target] {
        if view.is_me(machine) {
            continue;
        }
        if !available(link, account, machine).await? {
            if policy.files == Files::Designated
                || policy.computer.is_some() && !view.me().is_some_and(Member::is_machine)
            {
                return Err(format!("update {machine} to store files on the selected computer"));
            }
            return Ok(None);
        }
        if view.same(&target, home) {
            break;
        }
    }
    Ok(Some(UploadRoute { computer: target, _demand: demand }))
}

async fn available(link: &Link, account: &AccountName, machine: &MachineName) -> Result<bool, String> {
    use fastctx_types::access::Purpose;
    use fastctx_types::remote::{RemoteCall, RemoteReply};
    match link.call(machine, account, Purpose::Look, RemoteCall::Facts).await {
        Ok(Ok(RemoteReply::Facts(facts))) => Ok(facts.managed_files),
        Ok(Ok(_)) => Ok(false),
        Ok(Err(error)) => Err(error.message),
        Err(error) => Err(error.to_string()),
    }
}

/// A new attempt with the same operation can recover a lost response,
/// but will not change an access decision or decode a newer protocol.
pub fn upload_failure(error: crate::link::CallFailure) -> fastctx_types::ipc::Failure {
    use crate::link::CallFailure;
    use fastctx_types::ipc::Failure;
    let reason = format!("upload: {error}");
    match error {
        CallFailure::NotConnected { .. } | CallFailure::Unreachable { .. } | CallFailure::Unknown { .. } => {
            Failure::unanswered(reason)
        }
        CallFailure::Unreadable { .. } => Failure::new(reason),
        CallFailure::NotAllowed { .. }
        | CallFailure::Refused { .. }
        | CallFailure::NotMember { .. }
        | CallFailure::Offline { .. } => Failure::not_run(reason),
    }
}

pub mod files;
