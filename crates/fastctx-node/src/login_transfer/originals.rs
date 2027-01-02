//! Carry only the account originals named by this login's pins. The
//! source's directory is never merged. The receiver uses the ordinary file
//! upload lock, byte verification, and conditional storage record update.
use super::*;
use crate::attachments;
use fastctx_net::{link::Link, storage};
use fastctx_storage::rusqlite::Connection;
use fastctx_types::{
    attachments::{Attachment, UploadFile},
    storage::Original,
};

const DATA: &str = "originals";

#[derive(Serialize, Deserialize)]
pub(super) struct Claim {
    key: Original,
    file: UploadFile,
    copied: bool,
}

impl Claim {
    fn check(&self, ticket: &Ticket) -> Result<()> {
        ensure!(
            self.key.account.account == ticket.owner
                && self.key.account.hub == ticket.hub
                && self.key.opened == ticket.opened.as_millisecond()
                && self
                    .key
                    .id
                    .as_str()
                    .strip_prefix("file-")
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|v| v.is_ascii_hexdigit())),
            "unexpected storage account or file identifier"
        );
        Ok(())
    }

    fn source(&self, world: &WorldDir) -> Result<Option<PathBuf>> {
        let root = world.assets().join(DATA);
        let account = root.join(attachments::originals::account_dir(&self.key));
        let dir = account.join(self.key.id.as_str());
        if !files::present(&dir)? {
            return Ok(None);
        }
        ensure!(fs::canonicalize(&dir)? == dir, "a storage directory is a link");
        files::owned(&dir)?;
        let receipt: Attachment = files::read(&dir.join("receipt.json"))?;
        ensure!(
            receipt.original.as_deref() == Some(&self.key) && receipt.file == self.file,
            "original {} does not match its receipt",
            self.key.id
        );
        let name = Path::new(&receipt.path).file_name().context("stored file has no name")?;
        let file = dir.join(name);
        let meta = fs::symlink_metadata(&file)?;
        ensure!(meta.is_file() && meta.len() == self.file.size, "stored file {} is incomplete", self.key.id);
        Ok(Some(file))
    }
}

/// A live preflight takes one bounded snapshot per conversation. Never hold
/// a database reader while walking original files or checking receipts.
pub(super) enum Pins<'a> {
    Live(&'a crate::Node),
    Stopped(&'a Connection),
}

pub(super) fn collect(
    local: &Local,
    ticket: &Ticket,
    view: &View,
    pins: Pins<'_>,
    rooms: &mut [Room],
) -> Result<(Vec<Claim>, retained::Held)> {
    let mut by_id = BTreeMap::new();
    let mut held = retained::Held::default();
    let live: BTreeSet<_> = rooms.iter().map(|r| r.id.clone()).collect();
    let signer = local.key()?;
    for room in rooms {
        let read = |db: &Connection| {
            crate::records::Rows::in_transaction(db, room.id.as_str()).all::<Attachment>("attachment-pins")
        };
        let receipts = match pins {
            Pins::Live(node) => node.database.read_background_now(read)?,
            Pins::Stopped(db) => read(db)?,
        };
        let prior = addresses::former(local, &room.id, ticket)?;
        let mut inherited = BTreeSet::new();
        for receipt in receipts {
            let Some(key) = receipt.original else {
                if view.is_me(&receipt.owner.machine) || prior.contains(&receipt.owner.machine) {
                    held.add(local, &live, &room.id, receipt, &mut inherited, matches!(pins, Pins::Stopped(_)))?;
                }
                continue;
            };
            // A guest's files live on computers of the guest. A login
            // transfer must not take them from there.
            if key.account.account != ticket.owner {
                continue;
            }
            let mut claim = Claim { key: *key, file: receipt.file, copied: false };
            claim.check(ticket)?;
            if let Some(earlier) = by_id.get(&claim.key) {
                let earlier: &Claim = earlier;
                ensure!(earlier.file == claim.file, "conflicting pins for original {}", claim.key.id);
                continue;
            }
            claim.copied = claim.source(&local.world)?.is_some();
            by_id.insert(claim.key.clone(), claim);
        }
        if !inherited.is_empty() {
            let mut seat = ticket.residence(&room.appointment).map_err(anyhow::Error::msg)?;
            seat.inherited = inherited.into_iter().collect();
            room.appointment = Signed::new(&signer, Domain::LoginResidence, &seat);
            ensure!(room.appointment.data.0.len() <= 8192, "too many previous file holders in {}", room.id);
            ticket.residence(&room.appointment).map_err(anyhow::Error::msg)?;
        }
    }
    Ok((by_id.into_values().collect(), held))
}

pub(super) fn bytes(items: &[Claim]) -> u64 {
    items.iter().filter(|c| c.copied).fold(0, |n, c| n.saturating_add(c.file.size))
}

pub(super) fn copy(world: &WorldDir, packet: &Path, manifest: &mut Manifest) -> Result<()> {
    if !manifest.held.iter().any(|c| c.copied) {
        return Ok(());
    }
    let target = packet.join(DATA);
    files::new_dir(&target)?;
    for claim in manifest.held.iter().filter(|c| c.copied) {
        let source = claim.source(world)?.context("a stored original disappeared")?;
        let to = target.join(claim.key.id.as_str());
        files::original(&source, Some(&to), DATA)?;
        verify(&to, &claim.file)?;
    }
    manifest.trees.insert(DATA.into(), files::inspect(&target)?);
    Ok(())
}

pub(super) fn verify(path: &Path, expected: &UploadFile) -> Result<()> {
    use sha2::{Digest as _, Sha256};
    use std::io::Read;
    ensure!(fs::symlink_metadata(path)?.is_file(), "the original is not a file");
    let mut file = fs::open_regular(path)?;
    let mut buffer = vec![0; 256 * 1024];
    let mut hash = Sha256::new();
    let mut count = 0;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        hash.update(&buffer[..n]);
    }
    ensure!(
        count == expected.size && format!("{:x}", hash.finalize()) == expected.sha256,
        "the stored original differs from its registered bytes"
    );
    Ok(())
}

pub(super) fn check(world: &WorldDir, manifest: &Manifest) -> Result<()> {
    for claim in manifest.held.iter().filter(|c| c.copied) {
        verify(&claim.source(world)?.context("a stored original was removed")?, &claim.file)?;
    }
    Ok(())
}

pub(super) fn validate(ticket: &Ticket, manifest: &Manifest, packet: &Path) -> Result<()> {
    let mut keys = BTreeSet::new();
    for claim in &manifest.held {
        claim.check(ticket)?;
        ensure!(keys.insert(&claim.key), "a stored file occurs more than once");
        if claim.copied {
            verify(&packet.join(DATA).join(claim.key.id.as_str()), &claim.file)?;
        }
    }
    ensure!(
        manifest.held.iter().any(|c| c.copied) == manifest.trees.contains_key(DATA),
        "the stored file inventory is incomplete"
    );
    Ok(())
}

fn endpoints(link: &Link, ticket: &Ticket) -> Result<(String, String)> {
    let view = link.view();
    ticket.check(&view.hub, &view.directory).map_err(anyhow::Error::msg)?;
    let from = storage::id(view.member(&ticket.source.name).context("unknown sender")?);
    let to = storage::id(view.member(&ticket.target.name).context("unknown receiver")?);
    Ok((from, to))
}

async fn registered(link: &Link, claim: &Claim, from: &str) -> Result<Option<fastctx_types::storage::File>> {
    let (revision, current) = storage::files::get(link, &claim.key).await.map_err(anyhow::Error::msg)?;
    let Some(file) = current else {
        ensure!(revision.is_some(), "original {} was never registered", claim.key.id);
        return Ok(None);
    };
    ensure!(file.original == claim.key && file.file == claim.file, "the file record changed identity");
    ensure!(claim.copied || file.computer != from, "the sender has no bytes for stored original {}", claim.key.id);
    Ok(Some(file))
}

/// An absent source file can legitimately have moved or been deleted.
/// Resolve it before making the installation irreversible, then recheck
/// the latest record at the point of use.
pub(super) async fn check_missing(link: &Link, ticket: &Ticket, held: &[Claim]) -> Result<()> {
    let (from, _) = endpoints(link, ticket)?;
    for claim in held.iter().filter(|claim| !claim.copied) {
        claim.check(ticket)?;
        registered(link, claim, &from).await?;
    }
    Ok(())
}

/// A file may be shared by several conversations or have moved elsewhere
/// since the snapshot. Follow the current revision and never revive a
/// deleted file, replace another holder or drop a concurrent use.
pub(super) async fn receive(
    node: &Arc<crate::Node>,
    link: &Arc<Link>,
    ticket: &Ticket,
    manifest: &Manifest,
    dir: &Path,
) -> Result<()> {
    if manifest.held.is_empty() {
        return Ok(());
    }
    let (from, to) = endpoints(link, ticket)?;
    for claim in &manifest.held {
        claim.check(ticket)?;
        let Some(file) = registered(link, claim, &from).await? else { continue };
        if file.computer == from {
            let path = dir.join(DATA).join(claim.key.id.as_str());
            attachments::transfers::carried(node, link, file, path).await.map_err(|e| anyhow::Error::msg(e.message))?;
        } else if file.computer == to {
            let (here, saved) = (node.clone(), file.download());
            fastctx_platform::task::blocking(move || {
                attachments::verified_original(&here, &saved, &Default::default())
            })
            .await
            .map_err(|e| anyhow::Error::msg(e.message))?;
        }
    }
    Ok(())
}
