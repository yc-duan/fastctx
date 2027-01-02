//! Account originals live outside conversation directories. A conversation
//! may hold a reference but never controls a path on the storing machine.

use super::*;
use fastctx_net::storage;
use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubAccount;
use fastctx_types::storage::{File, Original, Use};

pub(crate) fn link(node: &Node, key: &Original) -> Result<Arc<fastctx_net::link::Link>, Failure> {
    let link = node.link_of(&key.account.hub).ok_or_else(|| failure("the file's network is not available"))?;
    storage::files::account(&link, key).map_err(Failure::refused)?;
    Ok(link)
}

pub(super) fn identity(
    node: &Node,
    account: &HubAccount,
    from: &MachineName,
    operation: &str,
) -> Result<Original, Failure> {
    let link = node.link_of(&account.hub).ok_or_else(|| failure("the upload account is not connected"))?;
    let view = link.view();
    let sender = view.member(from).ok_or_else(|| failure("the upload device is unknown"))?;
    let owner = view.account(&account.account).ok_or_else(|| failure("the upload account is unavailable"))?;
    if !view.logged_in(from, &account.account) || !view.me().is_some_and(|m| storage::owned(m, &account.account)) {
        return Err(Failure::refused("the original must be sent by a signed-in device to the account's own computer"));
    }
    let id = crate::speech::fixed_id("file", &[&storage::id(sender), operation]);
    Ok(Original { account: account.clone(), opened: owner.opened.as_millisecond(), id })
}

/// Each directory is private to a single account incarnation. A caller's
/// filename or path is never joined to it.
pub(crate) fn directory(node: &Node, key: &Original) -> std::path::PathBuf {
    node.world.assets().join("originals").join(account_dir(key)).join(key.id.as_str())
}

pub(crate) fn account_dir(key: &Original) -> String {
    let scope = fastctx_types::assets::records_key(key.account.hub.as_str(), &key.account.account, key.opened);
    format!("{:x}", Sha256::digest(scope.as_bytes()))
}

pub(crate) fn local(node: &Node, key: &Original, expected: &UploadFile) -> Result<Attachment, Failure> {
    let link = link(node, key)?;
    let view = link.view();
    if !view.me().is_some_and(|m| storage::owned(m, &key.account.account)) {
        return Err(Failure::refused("the file's account no longer owns this computer"));
    }
    let dir = directory(node, key);
    let mut receipt =
        references::optional::<Attachment>(&dir.join("receipt.json"))?.ok_or_else(Failure::original_gone)?;
    if receipt.original.as_deref() != Some(key) || &receipt.file != expected {
        return Err(failure("the file differs from its stored receipt"));
    }
    let leaf = Path::new(&receipt.path).file_name().ok_or_else(|| failure("the stored file has no filename"))?;
    receipt.path = crate::world::native(&dir.join(leaf));
    Ok(receipt)
}

pub(super) async fn register(
    node: &Node,
    attachment: &Attachment,
    received: fastctx_types::storage::Received,
) -> Result<bool, Failure> {
    let Some(key) = &attachment.original else { return Ok(false) };
    let mut added = false;
    let hub = link(node, key)?;
    let here = storage::id(hub.view().me().ok_or_else(|| failure("this computer is not registered"))?);
    let reference = Use { conversation: attachment.conversation().clone(), attachment: attachment.id.clone() };
    storage::files::update(&hub, key, |before| {
        let mut file = before.unwrap_or_else(|| File {
            original: *key.clone(),
            file: attachment.file.clone(),
            computer: here.clone(),
            name: node.machine(),
            created: jiff::Timestamp::now(),
            kept: false,
            received,
            first: reference.clone(),
            uses: Vec::new(),
        });
        if file.computer != here || file.file != attachment.file {
            return Err("this upload belongs to another file or computer".into());
        }
        added = !file.uses.contains(&reference);
        if added {
            file.uses.push(reference.clone());
        }
        Ok(Some(file))
    })
    .await
    .map_err(failure)?;
    if added {
        registration::confirmed(node, key).await;
    }
    Ok(added)
}

/// Recording a proof is optional. A missing, stale or damaged stamp makes
/// the next read verify the digest again. It never grants file access.
pub(super) fn remember(path: &Path, file: &UploadFile, proof: &fastctx_platform::file_read::Snapshot) {
    let bytes = format!("{} {}", file.sha256, proof.fingerprint());
    let _ = fastctx_platform::publish(
        &path.with_file_name("verified"),
        bytes.as_bytes(),
        fastctx_platform::Permissions::Private,
    );
}

pub(super) fn proven(path: &Path, file: &UploadFile, proof: &fastctx_platform::file_read::Snapshot) -> bool {
    fastctx_platform::disk::read(path.with_file_name("verified"))
        .is_ok_and(|bytes| bytes == format!("{} {}", file.sha256, proof.fingerprint()).as_bytes())
}

pub(super) fn stamp(path: &Path, file: &UploadFile) {
    if let Ok(handle) = fastctx_platform::file_read::open(path)
        && let Ok(metadata) = handle.metadata()
        && metadata.len() == file.size
        && let Ok(proof) = fastctx_platform::file_read::snapshot(&handle, &metadata)
    {
        remember(path, file, &proof);
    }
}

// Legacy originals live in conversation folders where a new marker
// would affect cleanup. Keep recent proofs in memory instead.
type Recent = std::collections::VecDeque<(PathBuf, String, fastctx_platform::file_read::Snapshot)>;
static RECENT: std::sync::LazyLock<Mutex<Recent>> = std::sync::LazyLock::new(Default::default);

pub(super) fn verified(path: &Path, file: &Attachment, proof: &fastctx_platform::file_read::Snapshot) -> bool {
    if file.original.is_some() {
        return proven(path, &file.file, proof);
    }
    RECENT.lock().iter().any(|(p, h, s)| p == path && h == &file.file.sha256 && s == proof)
}

pub(super) fn verified_now(path: &Path, file: &Attachment, proof: &fastctx_platform::file_read::Snapshot) {
    if file.original.is_some() {
        remember(path, &file.file, proof);
    } else if file.file.size >= 1 << 20 {
        let mut proofs = RECENT.lock();
        if proofs.len() >= 128 {
            proofs.pop_front();
        }
        proofs.push_back((path.to_owned(), file.file.sha256.clone(), proof.clone()));
    }
}
