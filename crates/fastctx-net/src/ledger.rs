//! A project's shared ledger (`world-network.md`, 共享账本): files written
//! once and never changed, such as journal entries and the versions of a
//! project's record, each entry signed by the machine or device that wrote
//! it.
//!
//! The hub keeps every entry of every project in the order it took them.
//! It takes an entry only from the member that signed it, and only when
//! none of the paths it writes is one the project has already: so two
//! machines writing the same version of something cannot both succeed, and
//! nothing written is ever overwritten. Every machine the project spans
//! keeps a copy and checks each entry's signature itself, which is how a
//! copy changed on some machine's disk is told.

mod submission;
pub use submission::Submission;

use fastctx_types::MachineName;
use fastctx_types::access::TownId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::ids::HubId;
use crate::sign::{Bytes, Domain, PublicKey, SecretKey, Signed};

/// Which part of the editor's view was explicitly replaced. The hub alone
/// has all locations, including those this account may not see.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectEdit {
    pub account: fastctx_types::AccountName,
    pub machines: bool,
    pub places: bool,
}

/// One entry: the files it adds to a project's ledger.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub hub: HubId,
    pub town: TownId,
    pub author: MachineName,
    /// The author's key, which signed the entry. The hub took the entry
    /// only from the member holding it.
    pub key: PublicKey,
    pub at: Timestamp,
    /// Set on an entry that writes a version of the project's record: the
    /// machines the project spans from this entry on.
    pub machines: Option<Vec<MachineName>>,
    pub files: Vec<File>,
    /// Original signature when the hub supplied locations hidden from the editor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submission: Option<Box<Submission>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Relative to the project's ledger, names joined by `/`.
    pub path: String,
    pub bytes: Bytes,
}

/// An entry as one account may read it, which the hub writes into that
/// account's records (§29, 2.4): the number the hub gave it, the machines
/// it names only where the account may work, and its files as the first
/// version tells them to such a reader. The hub's own statement: no
/// author's signature goes with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projection {
    pub seq: u64,
    pub at: Timestamp,
    /// The machine that wrote it, where the account may work on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<MachineName>,
    /// As `Entry::machines`, of those the account may work on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machines: Option<Vec<MachineName>>,
    pub files: Vec<File>,
}

/// What a projection was made by: the digest of the machines it took as
/// usable.
pub fn reader_digest(usable: &std::collections::BTreeSet<MachineName>) -> Vec<u8> {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    for name in usable {
        hasher.update(name.as_str().as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().to_vec()
}

/// The stream of `town`'s ledger in a reader's records.
pub fn reader_stream(town: &TownId, machines: &[u8]) -> String {
    format!("ledger/{town}/{}", reader_suffix(machines))
}

pub(crate) fn reader_suffix(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut suffix = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        write!(&mut suffix, "{byte:02x}").expect("writing to a string");
    }
    suffix
}

/// The entry `signed` holds, if the key it names signed it, for `town` of
/// `hub`, with paths a ledger can hold.
pub fn open(signed: &Signed, hub: &HubId, town: &TownId) -> Result<Entry, String> {
    let claimed: Entry = signed.claim().map_err(|error| format!("an unreadable ledger entry: {error}"))?;
    if claimed.hub != *hub || claimed.town != *town {
        return Err(format!("a ledger entry for the project {} of the hub {}", claimed.town, claimed.hub));
    }
    let entry: Entry = signed.open(&claimed.key, Domain::Ledger).map_err(|error| format!("a ledger entry: {error}"))?;
    if let Some(submission) = &entry.submission {
        submission.verify(&entry)?;
    }
    for file in &entry.files {
        check_path(&file.path)?;
    }
    Ok(entry)
}

/// Whether `path` may name a file in a ledger: relative, `/` between names,
/// and every name one that any system the World runs on can hold as it is.
pub fn check_path(path: &str) -> Result<(), String> {
    let invalid = |why: &str| Err(format!("{path:?} cannot be a path in a ledger: {why}"));
    if path.is_empty() {
        return invalid("it is empty");
    }
    for name in path.split('/') {
        if name.is_empty() || name == "." || name == ".." {
            return invalid("a name in it is empty, `.` or `..`");
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return invalid("a name ends with a dot or a space, which Windows drops");
        }
        if name.chars().any(|c| c.is_control() || "\\:<>\"|?*".contains(c)) {
            return invalid("a name holds a character Windows does not allow");
        }
        let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit());
        if reserved {
            return invalid("a name is one Windows reserves for a device");
        }
    }
    Ok(())
}

/// Whether two paths cannot both be in one ledger: the same on a system
/// that ignores case, or one a directory the other is in.
pub fn conflicts(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

/// Signs an entry as its author.
pub fn sign(key: &SecretKey, entry: &Entry) -> Signed {
    Signed::new(key, Domain::Ledger, entry)
}

/// The encoded size of the answer that hands `signed` to a machine.
pub fn handed_size(signed: &Signed) -> usize {
    crate::wire::encode(&crate::wire::Down::Told {
        id: u64::MAX,
        answer: Ok(crate::wire::Told::Entries { entries: vec![(u64::MAX, signed.clone())], more: false }),
    })
    .len()
}

/// Space left in the multipart envelope, including its signature and encoding.
pub fn fits(entry: &Entry) -> Result<usize, usize> {
    let signed = sign(&SecretKey::from_seed(&[0; 32]), entry);
    let sent = crate::wire::encode(&crate::wire::Up::Ask {
        id: u64::MAX,
        question: crate::wire::Question::LedgerWrite { town: entry.town.clone(), entry: signed.clone(), edit: None },
        submission: None,
    })
    .len();
    let size = handed_size(&signed).max(sent);
    let limit = crate::wire::PARTS_AT_MOST;
    if size <= limit { Ok(limit - size) } else { Err(size - limit) }
}
