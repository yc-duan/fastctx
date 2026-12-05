//! Where an account's skill folders are on this computer and what it wrote
//! into each (`Written`): the version, and every file as it stood once
//! written or taken in, by its digest, length, time and number — the
//! baseline the next change is found against, never a guess. Kept with the
//! state of the account's other user-level folders (`crate::user_files`),
//! one file a skill.

use fastctx_types::skill_tree::Entry;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

/// One file as this computer last saw it written: its digest (none for a
/// folder) and mode, and its length, time and number as the filesystem had
/// them then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Noted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    pub size: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<i128>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
}

impl Noted {
    pub(super) fn entry(&self, path: &str) -> Entry {
        Entry { path: path.to_string(), digest: self.digest.clone(), size: self.size, executable: self.executable }
    }
}

/// What this computer wrote of one skill into its folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Written {
    /// The skill's number; empty for one kept as one record.
    pub skill: String,
    /// The folder's name.
    pub name: String,
    pub version: u64,
    pub files: BTreeMap<String, Noted>,
    /// A version being written out, kept before its first file changed
    /// (`design-3`, 3.2.12): a stop while it is written finds each file as
    /// the version before had it, as this one has it, or changed by another
    /// program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<Writing>,
}

/// The version a folder is being brought to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Writing {
    pub version: u64,
    pub files: BTreeMap<String, Entry>,
}

/// A folder of skills on this computer and where its state is kept.
pub(super) struct Root {
    /// The folder the skills are in.
    pub dir: PathBuf,
    /// Where what was written into it is kept.
    pub state: PathBuf,
}

fn key(name: &str) -> String {
    let digest: String = Sha256::digest(name.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
    digest[..24].to_string()
}

impl Root {
    /// The skills' folder of a network's user-level folders.
    pub(super) fn of(place: &crate::user_files::Place) -> Self {
        Self { dir: place.dir("skills"), state: place.state("skills") }
    }

    fn skills(&self) -> PathBuf {
        self.state.join("skills")
    }

    /// What was written of each skill in this folder, by the folder's name.
    pub(super) fn load(&self) -> io::Result<BTreeMap<String, Written>> {
        let mut found = BTreeMap::new();
        let entries = match fastctx_platform::disk::read_dir(self.skills()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
            Err(error) => return Err(error),
        };
        for entry in entries.flatten() {
            let Ok(bytes) = fastctx_platform::disk::read(entry.path()) else { continue };
            if let Ok(written) = serde_json::from_slice::<Written>(&bytes) {
                found.insert(written.name.clone(), written);
            }
        }
        Ok(found)
    }

    pub(super) fn save(&self, written: &Written) -> io::Result<()> {
        fastctx_platform::ensure_private_dir(&self.skills())?;
        fastctx_platform::publish(
            &self.skills().join(format!("{}.json", key(&written.name))),
            &serde_json::to_vec(written).map_err(io::Error::other)?,
            fastctx_platform::Permissions::Private,
        )
    }

    /// Forgets what was written of every skill: the folder of skills gone,
    /// each is written again whole.
    pub(super) fn forget_all(&self) -> io::Result<()> {
        let entries = match fastctx_platform::disk::read_dir(self.skills()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        for entry in entries.flatten() {
            match fastctx_platform::disk::remove_file(entry.path()) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn forget(&self, name: &str) -> io::Result<()> {
        match fastctx_platform::disk::remove_file(self.skills().join(format!("{}.json", key(name)))) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// The folder of the skill `name`.
    pub(super) fn folder(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}
