//! A fork can outlive the parent whose directory still holds its samples
//! and generated files. Carry only slots identified by the surviving
//! conversation's pins, never the deleted resident or its credentials.
use super::*;
use crate::attachments::{lifetime::RETAINED, slot_name};
use fastctx_types::{Address, attachments::Attachment};

const GROUP: &str = "retained";

#[derive(Default)]
pub(super) struct Held {
    slots: BTreeMap<ResidentId, BTreeMap<String, Attachment>>,
}

fn slot(receipt: &Attachment) -> Result<&str> {
    let name = slot_name(receipt).unwrap_or(receipt.id.as_str());
    let path = Path::new(name);
    ensure!(path.file_name() == Some(path.as_os_str()) && !name.contains(['/', '\\', '\0']), "invalid retained slot");
    Ok(name)
}

/// Only the recorded leaf can be used, below the resident's own directory.
/// A path supplied by a client is not a path to open.
fn locate(base: &Path, wanted: &Attachment) -> Result<PathBuf> {
    ensure!(fs::canonicalize(base)? == base, "the attachment directory is missing or is a link: {}", base.display());
    let stored: Attachment = files::read(&base.join("receipt.json"))?;
    ensure!(
        stored.original.is_none()
            && stored.owner == wanted.owner
            && stored.conversation == wanted.conversation
            && stored.id == wanted.id
            && stored.file == wanted.file,
        "a pinned receipt differs from its holder: {}",
        wanted.id
    );
    let leaf = Path::new(&stored.path).file_name().context("an attachment has no filename")?;
    ensure!(leaf != "receipt.json", "invalid attachment filename");
    let file = base.join(leaf);
    let meta = fs::symlink_metadata(&file)?;
    ensure!(meta.is_file() && meta.len() == wanted.file.size, "invalid pinned file size");
    Ok(file)
}

fn check(base: &Path, wanted: &Attachment) -> Result<PathBuf> {
    let file = locate(base, wanted)?;
    originals::verify(&file, &wanted.file)
        .with_context(|| format!("missing or changed original {} in {}", wanted.id, wanted.owner.resident))?;
    Ok(file)
}

impl Held {
    pub fn ids(&self) -> BTreeSet<ResidentId> {
        self.slots.keys().cloned().collect()
    }
    pub fn bytes(&self) -> u64 {
        self.slots.values().flat_map(|v| v.values()).fold(0, |n, file| n.saturating_add(file.file.size))
    }

    /// Originals held by another computer must stay there. A moved home
    /// can have receipts in any of its previously verified spellings.
    pub fn add(
        &mut self,
        local: &Local,
        live: &BTreeSet<ResidentId>,
        room: &ResidentId,
        receipt: Attachment,
        inherited: &mut BTreeSet<Address>,
        verify: bool,
    ) -> Result<()> {
        let inspect = if verify { check } else { locate };
        let owner = &receipt.owner;
        let dir = local.world.conversation(&owner.resident);
        let name = slot(&receipt)?;
        let base = dir.attachments().join(name);
        if owner.resident != *room {
            inherited.insert(owner.clone());
        }
        if live.contains(&owner.resident) {
            inspect(&base, &receipt)?;
            return Ok(());
        }
        ensure!(
            owner.resident != *room && !files::present(&dir.about())? && files::present(&dir.path().join(RETAINED))?,
            "{room} needs an original held outside this login by {}; resolve the file before moving",
            owner.resident
        );
        let slots = self.slots.entry(owner.resident.clone()).or_default();
        if let Some(prior) = slots.get(name) {
            ensure!(*prior == receipt, "conflicting inherited originals");
            return Ok(());
        }
        inspect(&base, &receipt)?;
        slots.insert(name.to_owned(), receipt);
        Ok(())
    }

    pub fn copy(&self, world: &WorldDir, packet: &Path, manifest: &mut Manifest) -> Result<()> {
        if self.slots.is_empty() {
            return Ok(());
        }
        let output = packet.join(GROUP);
        files::unpublished(&output)?;
        for (id, slots) in &self.slots {
            let source = world.conversation(id);
            let to = output.join(id.as_str());
            files::unpublished(&to)?;
            files::unpublished(&to.join("attachments"))?;
            // This is the same retention marker used for a locally
            // deleted room. It never authorizes a read by itself.
            files::write(&to.join(RETAINED), &fastctx_types::access::Acting::Here)?;
            for (name, wanted) in slots {
                let from = source.attachments().join(name);
                let input = check(&from, wanted)?;
                let slot = to.join("attachments").join(name);
                files::unpublished(&slot)?;
                let leaf = input.file_name().context("missing attachment leaf")?;
                files::original(&input, Some(&slot.join(leaf)), GROUP)?;
                files::original(&from.join("receipt.json"), Some(&slot.join("receipt.json")), GROUP)?;
                check(&slot, wanted)?;
            }
        }
        manifest.trees.insert(GROUP.to_owned(), files::inspect(&output)?);
        Ok(())
    }
}

/// A retained parent may contain files alone, never an about file, a
/// database, an installation instruction or a room to reopen.
pub(super) fn validate(root: &Path, manifest: &Manifest, ticket: &Ticket) -> Result<()> {
    ensure!(manifest.trees.contains_key(GROUP) != manifest.retained.is_empty(), "incomplete retained file manifest");
    if manifest.retained.is_empty() {
        return Ok(());
    }
    let mut covered = BTreeSet::new();
    for room in &manifest.rooms {
        let seat = ticket.residence(&room.appointment).map_err(anyhow::Error::msg)?;
        covered.extend(seat.inherited);
    }
    for id in &manifest.retained {
        ensure!(
            id.agent() == ticket.agent && !manifest.rooms.iter().any(|room| &room.id == id),
            "retained directory overlaps an active room"
        );
        let base = root.join(GROUP).join(id.as_str());
        let marker: fastctx_types::access::Acting = files::read(&base.join(RETAINED))?;
        ensure!(
            marker == fastctx_types::access::Acting::Here && fs::read_dir(&base)?.count() == 2,
            "a retained directory has unexpected contents"
        );
        let mut count = 0;
        for entry in fs::read_dir(base.join("attachments"))? {
            let entry = entry?;
            let path = entry.path();
            let file: Attachment = files::read(&path.join("receipt.json"))?;
            ensure!(
                file.owner.resident == *id
                    && covered.contains(&file.owner)
                    && entry.file_name() == slot(&file)?
                    && fs::read_dir(&path)?.count() == 2,
                "unexpected attachment in a retained directory"
            );
            check(&path, &file)?;
            count += 1;
        }
        ensure!(count > 0, "missing inherited attachments");
    }
    Ok(())
}
