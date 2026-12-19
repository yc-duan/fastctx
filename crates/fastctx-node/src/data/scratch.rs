//! A scratch directory belongs to a single local place. Removal is
//! independent of deleting the conversation or discarding a replica.

use crate::Node;
use fastctx_platform::{disk, owned_directory};
use fastctx_types::{
    access::Acting,
    data::{Deletion, DeletionOutcome, ScratchKey, Temporary},
    layout::Kind,
};
use jiff::Timestamp;
use sha2::{Digest, Sha256};
use std::{io, path::Path, sync::Arc};

#[derive(Default)]
pub(super) struct Contents {
    pub bytes: u64,
    changed: Option<Timestamp>,
    files: u64,
    stamp: Sha256,
}

impl Contents {
    pub fn include(&mut self, path: &Path, metadata: &std::fs::Metadata, bytes: u64) {
        let modified = metadata.modified().ok().and_then(|time| Timestamp::try_from(time).ok());
        self.bytes += bytes;
        if !metadata.is_dir() || owned_directory::is_link(metadata) {
            self.files += 1;
            self.changed = self.changed.max(modified);
        }
        let key = path.as_os_str().as_encoded_bytes();
        self.stamp.update((key.len() as u64).to_le_bytes());
        self.stamp.update(key);
        self.stamp.update(metadata.len().to_le_bytes());
        self.stamp.update(modified.map(|ts| ts.as_nanosecond()).unwrap_or(0).to_le_bytes());
    }

    fn fingerprint(&self) -> String {
        format!("{:x}", self.stamp.clone().finalize())
    }

    pub fn describe(&self, room: String, title: String, guest: bool, busy: bool) -> Option<Temporary> {
        (self.files > 0).then(|| Temporary {
            key: ScratchKey { room, stamp: self.fingerprint() },
            bytes: self.bytes,
            changed: self.changed,
            title,
            guest,
            busy,
        })
    }
}

fn removed(node: &Arc<Node>, key: &ScratchKey) -> io::Result<u64> {
    let directory = node.world.conversations().join(&key.room);
    let scratch = directory.join("scratch");
    for path in [&directory, &scratch] {
        let meta = disk::symlink_metadata(path)?;
        if !meta.is_dir() || owned_directory::is_link(&meta) {
            return Err(io::Error::other("the working directory changed; refresh its listing"));
        }
    }
    let mut current = Contents::default();
    let unread = fastctx_platform::disk_usage::visit(&scratch, |path, meta, bytes| current.include(path, meta, bytes))?;
    if unread.entries > 0 || current.fingerprint() != key.stamp {
        return Err(io::Error::other("the working files changed; review them again"));
    }
    let retired = directory.join("scratch.emptied");
    {
        let _claimed = node
            .job_files
            .collect(vec![directory.clone()])
            .map_err(|_| io::Error::other("a job is using the working files"))?;
        if crate::job_index::running(&node.world)?.iter().any(|(_, path)| path.starts_with(&directory)) {
            return Err(io::Error::other("a command is running here"));
        }
        if disk::exists(&retired)? {
            owned_directory::delete(&retired)?;
        }
        disk::rename(&scratch, &retired)?;
    }
    owned_directory::delete(&retired)?;
    Ok(current.bytes)
}

async fn one(node: &Arc<Node>, key: ScratchKey) -> Result<u64, String> {
    let kind = Kind::of(&key.room).ok_or("unknown working directory")?;
    let action = match &kind {
        Kind::Home(id) => Some(crate::control_queue::gate(node, id)),
        Kind::Guest(_) | Kind::Visiting { .. } => None,
        Kind::Unplaced(_) => return Err("the working directory's owner is unknown".into()),
    };
    let _action = match &action {
        Some(gate) => Some(crate::gate_waits::action(node, kind.resident(), gate).await.map_err(|e| e.message)?),
        None => None,
    };
    let _place = node.places.deleting(&key.room).await.ok_or("the working directory is in use")?;
    if let Kind::Home(id) = kind {
        use crate::admission::seen::{self, Looker};
        if !seen::resident(node, Looker::Here(&Acting::Here), &id) {
            return Err("the conversation is not available".into());
        }
        node.residents.active(&id).map_err(|e| e.message)?;
        if node
            .residents
            .now(&id)
            .is_some_and(|n| n.turn.is_some() || n.activity == fastctx_types::residents::Activity::Busy)
        {
            return Err("the conversation is working".into());
        }
    }
    let node = node.clone();
    fastctx_platform::task::blocking(move || removed(&node, &key)).await.map_err(|e| e.to_string())
}

pub(super) async fn clear(node: &Arc<Node>, rooms: Vec<ScratchKey>) -> Vec<Deletion> {
    let mut results = Vec::new();
    for room in rooms {
        let name = room.room.clone();
        let outcome = match one(node, room).await {
            Ok(bytes) => DeletionOutcome::Deleted { bytes, finishing: None },
            Err(why) => DeletionOutcome::Refused { why },
        };
        results.push(Deletion { name, outcome });
    }
    results
}
