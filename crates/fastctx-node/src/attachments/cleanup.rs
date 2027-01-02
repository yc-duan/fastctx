//! Account changes wake the holder that may have obsolete bytes. Reconnect
//! also checks the account mirror for changes missed while offline. Missing
//! metadata alone is never permission to delete an original.

use super::*;
use fastctx_net::storage::{self, files};
use fastctx_platform::sync::Mutex;
use fastctx_types::account_records::Changed;
use fastctx_types::storage::{FILE_KIND, Original};
use std::{collections::BTreeSet, sync::LazyLock, time::Duration};

#[derive(Default)]
struct Pending {
    keys: BTreeSet<Original>,
    scan: bool,
}
static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(Default::default);
static READY: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn changed(node: &Node, hub: &fastctx_types::access::HubId, change: &Changed) {
    let Some(link) = node.link_of(hub) else { return };
    let Ok(id) = change.metadata.key.parse() else { return };
    let Ok(key) = files::key(&link, &change.account, id) else { return };
    let mut pending = PENDING.lock();
    if pending.keys.len() < 512 {
        pending.keys.insert(key);
    } else {
        pending.scan = true;
    }
    READY.notify_one();
}

pub(crate) fn reconnect() {
    PENDING.lock().scan = true;
    READY.notify_one();
}

fn folders(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut result = Vec::new();
    let children = match fastctx_platform::disk::read_dir(root) {
        Ok(children) => children,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(result),
        Err(error) => return Err(error),
    };
    for child in children {
        let child = child?;
        if child.file_type()?.is_dir() {
            result.push(child.path());
        }
    }
    Ok(result)
}

fn old(path: &Path) -> bool {
    fastctx_platform::disk::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age >= Duration::from_secs(24 * 60 * 60))
}

/// Leave live uploads alone. Rename within the same account before deleting
/// so a new transfer into the original directory cannot lose its bytes.
fn discard(folder: &Path, lock: FileLock) -> std::io::Result<()> {
    let retired = folder.with_file_name(crate::speech::new_id("discard").as_str());
    fastctx_platform::disk::rename(folder, &retired)?;
    drop(lock);
    fastctx_platform::owned_directory::delete(&retired)?;
    Ok(())
}

fn scan(node: &Node) -> Result<BTreeSet<Original>, Failure> {
    use fastctx_content::v2::{AccountSettings, Kind as _, item_of};
    let mut check = BTreeSet::new();
    for account in folders(&node.world.assets().join("originals")).map_err(failure)? {
        for folder in folders(&account).map_err(failure)? {
            let Some(name) = folder.file_name().and_then(|s| s.to_str()) else { continue };
            if name.starts_with("discard-") {
                fastctx_platform::owned_directory::delete(&folder).map_err(failure)?;
                continue;
            }
            if !name.starts_with("file-") {
                continue;
            }
            let receipt = folder.join("receipt.json");
            let file = if fastctx_platform::disk::exists(&receipt).map_err(failure)? {
                read_json::<Attachment>(&receipt)
            } else if old(&folder.join(registration::STAGED)) {
                read_json::<Attachment>(&folder.join(registration::STAGED))
            } else {
                let part = folder.join("upload.part");
                if old(&part)
                    && let Some(lock) = FileLock::try_acquire(&folder.join("upload.lock")).map_err(failure)?
                    && !fastctx_platform::disk::exists(&receipt).map_err(failure)?
                    && !fastctx_platform::disk::exists(folder.join(registration::STAGED)).map_err(failure)?
                    && old(&part)
                {
                    discard(&folder, lock).map_err(failure)?;
                }
                continue;
            };
            let Ok(file) = file else { continue };
            let item = item_of(&format!("{FILE_KIND}/{name}"));
            let Some(key) = file.original else { continue };
            if originals::directory(node, &key) != folder {
                continue;
            }
            let Ok(link) = originals::link(node, &key) else { continue };
            let view = link.view();
            let Some(me) = view.me().filter(|me| storage::owned(me, &key.account.account)) else { continue };
            let scope = fastctx_types::assets::records_key(key.account.hub.as_str(), &key.account.account, key.opened);
            if let Some(assets) = &node.assets
                && let Ok(Some(entry)) = assets.library.item(&scope, AccountSettings::STREAM, &item)
                && let Ok(value) = serde_json::from_slice::<fastctx_types::account_records::Record>(&entry.body)
                && value.body["computer"] == storage::id(me)
                && !value.metadata.deleted
                && !old(&folder.join(registration::STAGED))
            {
                continue;
            }
            check.insert(*key);
        }
    }
    Ok(check)
}

async fn inspect(node: &Arc<Node>, key: &Original) -> Result<(), Failure> {
    let folder = originals::directory(node, key);
    let finding = folder.clone();
    let locked = fastctx_platform::task::blocking(move || {
        let path = finding.join("receipt.json");
        let staging = finding.join(registration::STAGED);
        if !fastctx_platform::disk::exists(&path).map_err(failure)? && !old(&staging) {
            return Ok(None);
        }
        let lock = FileLock::try_acquire(&finding.join("upload.lock"))
            .map_err(failure)?
            .ok_or_else(|| failure("the file is still being stored"))?;
        let staged = if old(&staging) { references::optional::<Attachment>(&staging)? } else { None };
        let receipt = references::optional::<Attachment>(&path)?;
        let (receipt, unfinished) = match (receipt, staged) {
            (Some(receipt), Some(staged)) if receipt == staged => (receipt, true),
            (Some(receipt), _) => (receipt, false),
            (None, Some(staged)) => (staged, true),
            (None, None) => return Ok(None),
        };
        Ok::<_, Failure>(Some((lock, receipt, unfinished)))
    })
    .await?;
    let Some((lock, receipt, unfinished)) = locked else { return Ok(()) };
    if receipt.original.as_deref() != Some(key) {
        return Err(failure("unexpected file receipt"));
    }
    let link = originals::link(node, key)?;
    let view = link.view();
    let Some(me) = view.me().filter(|me| storage::owned(me, &key.account.account)) else { return Ok(()) };
    let (revision, file) = files::get(&link, key).await.map_err(failure)?;
    match file {
        None if revision.is_some() => {}
        None if unfinished => registration::retire(&link, key).await?,
        Some(file) if file.computer != storage::id(me) && file.file == receipt.file => {}
        Some(file) if unfinished && file.file == receipt.file => {
            registration::confirmed(node, key).await;
            return Ok(());
        }
        _ => return Ok(()),
    }
    fastctx_platform::task::blocking(move || discard(&folder, lock)).await.map_err(failure)
}

pub(crate) fn start(node: &Arc<Node>) {
    let node = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut scan_at = tokio::time::Instant::now();
            let mut retry = BTreeSet::new();
            loop {
                let next = if retry.is_empty() {
                    scan_at
                } else {
                    scan_at.min(tokio::time::Instant::now() + Duration::from_secs(30))
                };
                tokio::select! {
                    ()=READY.notified()=>{tokio::time::sleep(Duration::from_millis(125)).await;}
                    ()=tokio::time::sleep_until(next)=>{}
                }
                let Some(node) = node.upgrade() else { return };
                let Pending { mut keys, scan: all } = std::mem::take(&mut *PENDING.lock());
                if all || tokio::time::Instant::now() >= scan_at {
                    let checking = node.clone();
                    match fastctx_platform::task::blocking(move || scan(&checking)).await {
                        Ok(found) => keys.extend(found),
                        Err(error) => node.log.line(format_args!("checking stored files: {error}")),
                    }
                    scan_at = tokio::time::Instant::now() + Duration::from_secs(3600);
                }
                keys.append(&mut retry);
                for key in keys {
                    if inspect(&node, &key).await.is_err() {
                        retry.insert(key);
                    }
                }
            }
        }
    });
}
