//! Account storage for interactive and command-line clients. Bind later
//! operations to the same login that supplied the settings and directory.

mod download;
pub use download::save_as;

use crate::{Error, World};
use fastctx_types::{
    AccountName, Address, HubName,
    attachments::{Attachment, UploadTarget},
    composer::{Target, UploadScope},
    data::{Cleared, CopyHeld, DataCall, DataReply},
    storage::{Answer, Change, Conversation, Entry, Policy, Request, Transfer, View},
};
use std::collections::BTreeSet;

fn unexpected(wanted: &str) -> Error {
    Error::Unexpected(format!("expected {wanted}"))
}

async fn ask(
    world: &World,
    hub: Option<HubName>,
    account: Option<AccountName>,
    request: Request,
) -> Result<Answer, Error> {
    let call = DataCall::Storage { hub, account, request: Box::new(request) };
    match world.data(call).await? {
        DataReply::Storage { answer } => Ok(*answer),
        _ => Err(unexpected("an account storage reply")),
    }
}

pub async fn settings(world: &World, hub: Option<HubName>, account: Option<AccountName>) -> Result<View, Error> {
    match ask(world, hub, account, Request::Settings).await? {
        Answer::Settings { view } => Ok(*view),
        _ => Err(unexpected("the storage settings")),
    }
}

async fn scoped(world: &World, view: &View, request: Request) -> Result<Answer, Error> {
    if !view.supported {
        return Err(Error::Other("update the hub to manage storage".into()));
    }
    ask(world, Some(view.hub.clone()), Some(view.account.clone()), request).await
}

/// A full revision is compared before saving. Keep an unavailable explicit
/// destination for the user to resolve rather than routing to another one.
pub async fn save(world: &World, view: &View, mut policy: Policy) -> Result<View, Error> {
    let visible = |id: &str| view.devices.iter().any(|d| d.id == id);
    policy.pinned.retain(|key, list| visible(key) && !list.is_empty());
    policy.devices.retain(|key, _| visible(key));
    policy.validate().map_err(Error::Other)?;
    match scoped(world, view, Request::Save { expected: view.version, policy }).await? {
        Answer::Settings { view: changed } if changed.network == view.network && changed.account == view.account => {
            Ok(*changed)
        }
        _ => Err(unexpected("the saved preferences")),
    }
}

/// Resolve a directory invalidation against the same account. A deletion
/// can race the point read, in which case the entry is absent.
pub async fn file(world: &World, view: &View, id: fastctx_types::NoticeId) -> Result<Option<Entry>, Error> {
    match scoped(world, view, Request::File { id: id.clone() }).await? {
        Answer::Changed { entry }
            if entry.as_ref().is_none_or(|e| {
                e.file.original.id == id
                    && e.file.original.account.hub == view.network
                    && e.file.original.account.account == view.account
            }) =>
        {
            Ok(entry.map(|e| *e))
        }
        _ => Err(unexpected("the requested file in this account")),
    }
}

/// Cursors are opaque. Do not assume that either key ordering or page
/// boundaries are the same on two versions of a peer.
pub async fn files(world: &World, view: &View) -> Result<Vec<Entry>, Error> {
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let mut after = None;
    loop {
        let Answer::Files { page } = scoped(world, view, Request::Files { after }).await? else {
            return Err(unexpected("the file directory"));
        };
        entries.extend(page.entries);
        let Some(next) = page.after else { break };
        if !seen.insert(next.clone()) {
            return Err(unexpected("a new page of files"));
        }
        after = Some(next);
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.file.created));
    Ok(entries)
}

pub async fn histories(world: &World, view: &View) -> Result<Vec<Conversation>, Error> {
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    let mut after = None;
    loop {
        let call = DataCall::Histories { hub: Some(view.hub.clone()), account: Some(view.account.clone()), after };
        let DataReply::Histories { page } = world.data(call).await? else {
            return Err(unexpected("the conversation directory"));
        };
        entries.extend(page.entries);
        let Some(next) = page.after else { break };
        if !seen.insert(next.clone()) {
            return Err(unexpected("a new page of history"));
        }
        after = Some(next);
    }
    entries.sort_by_key(|c| std::cmp::Reverse(c.active_ms));
    Ok(entries)
}

/// A change to a directory entry read from this account.
#[derive(Clone, Copy)]
pub enum FileAction<'a> {
    Keep(bool),
    Move(&'a str),
    Delete,
}

pub async fn change(world: &World, view: &View, entry: &Entry, action: FileAction<'_>) -> Result<Option<Entry>, Error> {
    let id = entry.file.original.id.clone();
    let expected = entry.version;
    let request = match action {
        FileAction::Keep(kept) => Request::Keep { id, expected, kept },
        FileAction::Move(device) => Request::Transfer {
            transfer: Box::new(Transfer { computer: device.to_owned(), id, expected, change: Change::Move }),
        },
        FileAction::Delete => Request::Delete { id, expected },
    };
    match scoped(world, view, request).await? {
        Answer::Changed { entry } => Ok(entry.map(|e| *e)),
        _ => Err(unexpected("confirmation of a file change")),
    }
}

/// Add a reference to an existing shared input. This never posts a message.
pub async fn add_to_draft(world: &World, view: &View, entry: &Entry, who: &Address) -> Result<Attachment, Error> {
    let written = fastctx_types::access::Written { name: who.machine.clone(), hub: Some(view.hub.clone()) };
    let snapshot = world.composer(who.resident.clone(), Some(written), fastctx_types::composer::Request::Read).await?;
    let scope = UploadScope {
        operation: crate::composer::watch_id()?,
        epoch: snapshot.composer.draft.epoch,
        target: Target::Draft,
    };
    attach(
        world,
        view,
        entry,
        who.machine.clone(),
        UploadTarget::Resident { resident: who.resident.clone() },
        Some(scope),
    )
    .await
}

/// Register an independent use of an existing original. A supplied scope
/// binds the operation to a precise draft or queue entry and epoch.
pub async fn attach(
    world: &World,
    view: &View,
    entry: &Entry,
    home: fastctx_types::MachineName,
    target: UploadTarget,
    composer: Option<UploadScope>,
) -> Result<Attachment, Error> {
    let operation = match &composer {
        Some(c) => c.operation.clone(),
        None => crate::composer::watch_id()?,
    };
    let confirm = composer.is_some();
    let transfer = Transfer {
        id: entry.file.original.id.clone(),
        expected: entry.version,
        computer: entry.file.computer.clone(),
        change: Change::Attach { home, target: Box::new(target), operation, composer },
    };
    match scoped(world, view, Request::Transfer { transfer: Box::new(transfer) }).await? {
        Answer::Attached { attachment, composer } if !confirm || composer.is_some() => Ok(*attachment),
        _ => Err(unexpected("a receipt for the stored original")),
    }
}

pub async fn cached(world: &World, view: &View, only: Option<Vec<CopyHeld>>, apply: bool) -> Result<Cleared, Error> {
    let call = DataCall::ClearCopies { hub: view.network.to_string(), account: view.account.to_string(), only, apply };
    match world.data(call).await? {
        DataReply::Cleared(result) => Ok(result),
        _ => Err(unexpected("a cache report")),
    }
}
