//! Small, versioned file records. The hub orders reference changes so a
//! concurrent reuse and the release of a last reference cannot both win.

use crate::link::Link;
use fastctx_types::account_records::{Request, Response};
use fastctx_types::storage::{FILE_KIND, File, Original};

pub fn account(link: &Link, key: &Original) -> Result<(), String> {
    let view = link.view();
    if !view.storage
        || view.hub != key.account.hub
        || view.account(&key.account.account).is_none_or(|a| a.opened.as_millisecond() != key.opened || a.locked)
    {
        return Err("the file's account is no longer available".into());
    }
    Ok(())
}

pub async fn get(link: &Link, key: &Original) -> Result<(Option<u64>, Option<File>), String> {
    account(link, key)?;
    let request = Request::Read { kind: FILE_KIND.into(), key: key.id.to_string() };
    let Response::Read { record } = link.account_records(&key.account.account, request).await? else {
        return Err("the hub did not return the file record".into());
    };
    account(link, key)?;
    let Some(record) = record else { return Ok((None, None)) };
    let version = Some(record.metadata.version);
    if record.metadata.deleted {
        return Ok((version, None));
    }
    let file: File = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
    file.check(key)?;
    Ok((version, Some(file)))
}

/// Change only the current revision. A missing record with a version is
/// a tombstone and an upload retry must never recreate it.
pub async fn update(
    link: &Link,
    key: &Original,
    mut change: impl FnMut(Option<File>) -> Result<Option<File>, String>,
) -> Result<Option<File>, String> {
    for _ in 0..8 {
        let (version, current) = get(link, key).await?;
        let next = change(current.clone())?;
        if current == next {
            return Ok(next);
        }
        if current.is_none() && version.is_some() {
            return Err("the original has already been deleted".into());
        }
        let request = match next.as_ref() {
            Some(file) => {
                file.check(key)?;
                Request::Write {
                    kind: FILE_KIND.into(),
                    key: key.id.to_string(),
                    expected: version,
                    body: serde_json::to_value(file).map_err(|e| e.to_string())?,
                }
            }
            None => Request::Delete { kind: FILE_KIND.into(), key: key.id.to_string(), expected: version },
        };
        match link.account_records(&key.account.account, request).await? {
            Response::Written { .. } => return Ok(next),
            Response::Conflict { .. } => continue,
            _ => return Err("the hub did not confirm the file change".into()),
        }
    }
    Err("the file changed repeatedly; try again".into())
}

/// Bind a file name to the current incarnation of the signed-in account.
pub fn key(link: &Link, name: &fastctx_types::AccountName, id: fastctx_types::NoticeId) -> Result<Original, String> {
    let view = link.view();
    let owner = view.account(name).filter(|a| !a.locked).ok_or("the file's account is unavailable")?;
    if !view.storage {
        return Err(super::OLD.into());
    }
    if !view.logged_in(&view.me, name) {
        return Err("sign in to the account to manage files".into());
    }
    Ok(Original {
        account: fastctx_types::access::HubAccount { hub: view.hub.clone(), account: name.clone() },
        opened: owner.opened.as_millisecond(),
        id,
    })
}

/// Resolve the current computer for an immutable receipt.
pub async fn locate(
    link: &Link,
    attachment: &mut fastctx_types::attachments::Attachment,
) -> Result<(), fastctx_types::ipc::Failure> {
    let Some(key) = attachment.original.as_deref() else { return Ok(()) };
    attachment.owner.machine = holder(link, key, &attachment.file).await?;
    Ok(())
}

async fn holder(
    link: &Link,
    key: &Original,
    expected: &fastctx_types::attachments::UploadFile,
) -> Result<fastctx_types::MachineName, fastctx_types::ipc::Failure> {
    use fastctx_types::ipc::Failure;
    let (_, file) = get(link, key).await.map_err(Failure::new)?;
    let file = file.ok_or_else(Failure::original_gone)?;
    if &file.file != expected {
        return Err(Failure::refused("the file differs from its stored description"));
    }
    let view = link.view();
    let owner = super::computer(&view, &key.account.account, &file.computer)
        .ok_or_else(|| Failure::not_run(format!("the storage computer {} is not available", file.name)))?;
    Ok(owner.name.clone())
}

/// Cached files are user operations. A cached digest grants no access
/// after a sign-out, deletion, or replacement of the account.
pub async fn stored(
    link: &Link,
    key: &Original,
    expected: &fastctx_types::attachments::UploadFile,
) -> Result<fastctx_types::data::DataReply, fastctx_types::ipc::Failure> {
    let check = || {
        let view = link.view();
        if !view.logged_in(&view.me, &key.account.account) {
            return Err(fastctx_types::ipc::Failure::refused("sign in to the file's account"));
        }
        Ok(())
    };
    check()?;
    let machine = holder(link, key, expected).await?;
    check()?;
    Ok(fastctx_types::data::DataReply::Located { machine })
}

pub(super) async fn list(
    link: &Link,
    account: &fastctx_types::AccountName,
    after: Option<fastctx_types::NoticeId>,
) -> Result<fastctx_types::storage::Answer, String> {
    if !link.view().storage {
        return Err(super::OLD.into());
    }
    let Response::FilePage { mut page } = link.account_records(account, Request::FilePage { after }).await? else {
        return Err("the hub did not return the file directory".into());
    };
    let view = link.view();
    let names: std::collections::BTreeMap<_, _> =
        view.machines().filter(|m| super::owned(m, account)).map(|m| (super::id(m), m.name.clone())).collect();
    for entry in &mut page.entries {
        entry.file.check(&key(link, account, entry.file.original.id.clone())?)?;
        if let Some(name) = names.get(&entry.file.computer) {
            entry.file.name = name.clone();
        }
    }
    Ok(fastctx_types::storage::Answer::Files { page })
}

const CHANGED: &str = "this file changed elsewhere; reload it before confirming";

pub(super) async fn edit(
    link: &Link,
    account: &fastctx_types::AccountName,
    id: fastctx_types::NoticeId,
    expected: u64,
    keep: Option<bool>,
) -> Result<fastctx_types::storage::Answer, String> {
    use fastctx_types::storage::{Answer, Entry};
    let original = key(link, account, id)?;
    let (version, file) = get(link, &original).await?;
    let Some(mut file) = file else { return Ok(Answer::Changed { entry: None }) };
    if version != Some(expected) {
        return Err(CHANGED.into());
    }
    let next = keep.and_then(|kept| {
        file.kept = kept;
        (kept || !file.uses.is_empty()).then_some(file)
    });
    let kind = FILE_KIND.to_string();
    let key = original.id.to_string();
    let request = match &next {
        Some(file) => Request::Write {
            kind,
            key,
            expected: version,
            body: serde_json::to_value(file).map_err(|e| e.to_string())?,
        },
        None => Request::Delete { kind, key, expected: version },
    };
    match link.account_records(account, request).await? {
        Response::Written { metadata } => {
            Ok(Answer::Changed { entry: next.map(|file| Box::new(Entry { file, version: metadata.version })) })
        }
        Response::Conflict { .. } => Err(CHANGED.into()),
        _ => Err("the hub did not confirm the file change".into()),
    }
}
