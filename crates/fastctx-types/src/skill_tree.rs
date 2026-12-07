//! An account's skills kept as trees of files (`account.skill-head` and
//! `account.skill-file` in the account's records, the stream `skills/tree`):
//! what a version and a file record say, how a tree's digest is reckoned,
//! and what a skill folder's `SKILL.md` names it and says of it.
//!
//! A skill is a folder: its name is the name it is called by, unique in the
//! account however its letters are cased; its `SKILL.md` may give it a name
//! to show and says when it applies. A version is the whole folder, each
//! file's bytes an object; a version changes only the files that changed.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The stream skills kept as trees go in, in the account's records scope.
pub const STREAM: &str = "skills/tree";
/// The beginning of every head's item and order key.
pub const HEADS: &str = "h/";

/// The most characters of a skill folder's name.
pub const NAME_MOST: usize = 128;

/// A version of a skill, as its head record says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    /// The skill's own number, kept as it is renamed.
    pub skill: String,
    pub version: u64,
    /// The version this one was made from; none for the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<u64>,
    /// The folder's name: what the skill is called by.
    pub name: String,
    /// The name its `SKILL.md` gives, where that is not the folder's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// When it applies, as its `SKILL.md` says (`said`).
    pub description: String,
    /// The digest of the whole tree (`tree_digest`).
    pub tree: String,
    pub files: u64,
    pub bytes: u64,
    /// The machine it was written on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<crate::MachineName>,
    pub at: jiff::Timestamp,
    /// Taken down: kept with its versions, written out nowhere, and brought
    /// back by restoring it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retired: bool,
}

/// One file of a skill, as its record says; its bytes are the record's one
/// object, none for a folder or an empty file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub skill: String,
    pub path: String,
    pub size: u64,
    /// The digest of its bytes, as the object is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
    /// An empty folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
    /// The version that wrote this record.
    pub version: u64,
}

/// One file of a tree as a reading or a commit names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    /// The digest of its bytes, hex; none for an empty folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    pub size: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub executable: bool,
}

impl Entry {
    pub fn is_folder(&self) -> bool {
        self.digest.is_none()
    }
}

impl From<&FileRecord> for Entry {
    fn from(record: &FileRecord) -> Self {
        Self {
            path: record.path.clone(),
            digest: if record.dir { None } else { Some(record.digest.clone().unwrap_or_else(empty_digest)) },
            size: record.size,
            executable: record.executable,
        }
    }
}

/// A change a commit makes to a tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    /// A file: its bytes an object given to the hub before the commit, under
    /// the account's records scope; none when it is empty.
    Put {
        path: String,
        digest: String,
        size: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        executable: bool,
    },
    /// An empty folder.
    Folder {
        path: String,
    },
    Delete {
        path: String,
    },
}

impl Change {
    pub fn path(&self) -> &str {
        match self {
            Self::Put { path, .. } | Self::Folder { path } | Self::Delete { path } => path,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The digest of no bytes: an empty file's.
pub fn empty_digest() -> String {
    hex(&Sha256::digest([]))
}

/// The digest of `bytes`, as their object is named.
pub fn digest_of(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// A head's item and order key.
pub fn head_item(skill: &str) -> String {
    format!("{HEADS}{skill}")
}

/// The beginning of the item and order key of every file of `skill`.
pub fn files_of(skill: &str) -> String {
    format!("f/{skill}/")
}

/// A file's item and order key: its path's digest, the path itself in the
/// record, as keys are at most 64 bytes.
pub fn file_item(skill: &str, path: &str) -> String {
    format!("{}{}", files_of(skill), &hex(&Sha256::digest(path.as_bytes()))[..40])
}

/// The digest of a tree: of each file in the order of its path, its path,
/// its digest or that it is a folder, its size and whether it runs.
pub fn tree_digest<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> String {
    let mut sorted: Vec<&Entry> = entries.into_iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut hasher = Sha256::new();
    for entry in sorted {
        hasher.update(entry.path.as_bytes());
        hasher.update([0]);
        hasher.update(entry.digest.as_deref().unwrap_or("/").as_bytes());
        hasher.update([0]);
        hasher.update(entry.size.to_string().as_bytes());
        hasher.update([0]);
        hasher.update(if entry.executable { b"x\n" } else { b"-\n" });
    }
    hex(&hasher.finalize())
}

/// Whether `name` may be a skill folder's name, the name it is called by:
/// letters and digits of any script, `-`, `_` and `.` within, at most
/// `NAME_MOST` characters, and a name every computer can give a folder.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= NAME_MOST
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && crate::skill_files::validate_path(name).is_ok()
}

/// What a skill's `SKILL.md` says of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// The name its front matter gives; empty when none.
    pub title: String,
    /// When it applies: its front matter's description, else the first
    /// paragraph of its text.
    pub description: String,
    /// Its text after the front matter.
    pub body: String,
}

/// Reads what `text`, a `SKILL.md`, says: front matter that cannot be read
/// is taken as text, never refused.
pub fn said(text: &str) -> Said {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (header, body) = front_matter(text).unwrap_or((None, text));
    let field = |name: &str| {
        header
            .as_ref()
            .and_then(|mapping: &serde_yaml_ng::Mapping| mapping.get(name))
            .and_then(|value| value.as_str().map(str::to_string))
            .map(|value| value.trim().to_string())
            .unwrap_or_default()
    };
    let mut description = field("description");
    if description.is_empty() {
        description = first_paragraph(body);
    }
    Said { title: field("name"), description, body: body.trim().to_string() }
}

/// The front matter of `text` and what follows it, when it begins with one.
fn front_matter(text: &str) -> Option<(Option<serde_yaml_ng::Mapping>, &str)> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    let mut end = first.len();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            let header = serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(&text[first.len()..end]).ok();
            return Some((header, &text[end + line.len()..]));
        }
        end += line.len();
    }
    None
}

/// The first paragraph of `body` that is not a heading, its lines joined.
fn first_paragraph(body: &str) -> String {
    let mut paragraph: Vec<&str> = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !paragraph.is_empty() {
                break;
            }
            continue;
        }
        if paragraph.is_empty() && line.starts_with('#') {
            continue;
        }
        paragraph.push(line);
    }
    paragraph.join(" ")
}

/// What is wrong with a tree: a path no computer can name, two paths alike
/// however their letters are cased, a file named as a folder, or no
/// `SKILL.md` at its top.
pub fn validate_tree(entries: &[Entry]) -> Result<(), String> {
    let mut names = std::collections::BTreeMap::new();
    let mut folders = std::collections::BTreeMap::new();
    for entry in entries {
        crate::skill_files::validate_path(&entry.path)?;
        let mut prefix = String::new();
        let components: Vec<&str> = entry.path.split('/').collect();
        for component in &components[..components.len() - 1] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            if folders
                .insert(crate::skill_files::path_key(&prefix), prefix.clone())
                .is_some_and(|prior| prior != prefix)
            {
                return Err(format!("{prefix} and another folder differ only in how their letters are cased"));
            }
        }
        if names.insert(crate::skill_files::path_key(&entry.path), entry.is_folder()).is_some() {
            return Err(format!("{} and another path differ only in how their letters are cased", entry.path));
        }
    }
    for (key, _) in folders.iter() {
        if names.get(key) == Some(&false) {
            return Err(format!("{key} is both a file and a folder"));
        }
    }
    if !entries.iter().any(|entry| entry.path == "SKILL.md" && !entry.is_folder()) {
        return Err(words::NEEDS_SKILL_MD.into());
    }
    Ok(())
}

/// Whether a skill kept as a tree can be shown to a release before trees as
/// the skill it knows: a name, a one-line sentence and a size its own checks
/// take (`skills::Skill::validate`, `skill_files::ENCODED_LIMIT`).
pub fn earlier_visible(head: &Head) -> bool {
    let description = head.description.trim();
    // Each file's bytes as base64, with room for its path and its fields.
    let encoded = head.bytes.div_ceil(3) * 4 + head.files * 1200 + 4096;
    !head.retired
        && crate::skills::valid_name(&head.name)
        && !description.is_empty()
        && !description.contains('\n')
        && description.chars().count() <= crate::skills::DESCRIPTION_MOST
        && encoded <= crate::skill_files::ENCODED_LIMIT as u64
}

pub mod words {
    pub const NAME: &str = "a skill folder's name is the name it is called by: letters and digits of any script, and - _ . within, at most 128 characters";
    pub const NEEDS_SKILL_MD: &str = "a skill folder needs a SKILL.md at its top";
    pub const OLDER_HUB: &str =
        "the hub runs an earlier Fastctx that keeps skills as single records; update the hub to keep skills as folders";
    pub const EARLIER_CLIENT: &str = "this skill is kept as a folder by a newer Fastctx; update this app to change it";
    pub fn taken(name: &str) -> String {
        format!("a skill named {name} already exists")
    }
    pub fn missing(name: &str) -> String {
        format!("there is no skill {name}")
    }
}
