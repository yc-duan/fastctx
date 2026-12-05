//! The kinds of an account's skills kept as trees of files
//! (`account.skill-head`, `account.skill-file`), in the account's records
//! scope, in a stream the hub orders. Each file of a skill is one record
//! naming its path, size and whether it runs, its bytes the record's one
//! object; each version is one head record, written after the files it
//! changed, naming the digest of the whole tree. A device writes a version
//! out only once the files it holds make up the tree its newest head names,
//! so a version that spans several frames is never seen in part.
//!
//! The stream's name begins with `skills`, a stream the hub orders as every
//! release knows it (`HUB_ORDERED`): a device of a release before these kinds
//! keeps their records in their frames, unjudged, and treats the stream as
//! the hub's.

use super::kind::{Actor, Deletion, Holding, Import, Kind};
use super::{Entry, KindRecord};
use crate::State;

/// The stream both kinds go in.
pub const SKILL_TREE: &str = "skills/tree";

/// The longest body of either kind: a head names no files, a file record
/// holds no bytes.
const BODY_BYTES: usize = 32 * 1024;

fn json(body: &[u8], what: &str) -> Result<serde_json::Value, String> {
    if body.len() > BODY_BYTES {
        return Err(format!("a skill's {what} record is a short one"));
    }
    serde_json::from_slice(body).map_err(|error| format!("a skill's {what} record is not JSON: {error}"))
}

fn named(value: &serde_json::Value, what: &str) -> Result<(), String> {
    match (
        value.get("skill").and_then(serde_json::Value::as_str),
        value.get("version").and_then(serde_json::Value::as_u64),
    ) {
        (Some(skill), Some(_)) if !skill.is_empty() => Ok(()),
        _ => Err(format!("a skill's {what} record names its skill and version")),
    }
}

/// A version of a skill: its name, description and the digest of its tree.
pub struct AccountSkillHead;

impl Kind for AccountSkillHead {
    /// `account.skill-head` in the registry (`fastctx_sync::registry`),
    /// whose order only grows.
    const KIND: u16 = 57;
    const SCHEMA: u16 = 1;
    const STREAM: &'static str = SKILL_TREE;
    const HOLDING: Holding = Holding::Readers;
    const ROLES: &'static [&'static str] = &[];
    const RETENTION: Option<u64> = None;
    const DELETION: Deletion = Deletion::Tombstone;
    const IMPORT: Import = Import::Nothing;
    type Value = Vec<u8>;

    fn encode(value: &Vec<u8>) -> Vec<u8> {
        value.clone()
    }

    fn decode(body: &[u8]) -> Result<Vec<u8>, String> {
        let value = json(body, "head")?;
        named(&value, "head")?;
        match value.get("tree").and_then(serde_json::Value::as_str) {
            Some(tree) if tree.len() == 64 => Ok(body.to_vec()),
            _ => Err("a skill's head names the digest of its tree".into()),
        }
    }

    /// The hub alone orders the stream: a head refers to no object.
    fn authorize(_actor: &Actor<'_>, _before: Option<&Entry>, after: &KindRecord) -> Result<(), String> {
        match &after.record.state {
            State::Gone => Ok(()),
            State::Is { body, objects } => {
                Self::decode(body)?;
                if !objects.is_empty() {
                    return Err("a skill's head refers to no object".into());
                }
                Ok(())
            }
        }
    }

    fn subscription(scope: &str, _stream: &str) -> String {
        format!("{SKILL_TREE}:{scope}")
    }
}

/// One file of a skill: its path, size and mode, its bytes the one object.
pub struct AccountSkillFile;

impl Kind for AccountSkillFile {
    /// `account.skill-file` in the registry, whose order only grows.
    const KIND: u16 = 58;
    const SCHEMA: u16 = 1;
    const STREAM: &'static str = SKILL_TREE;
    const HOLDING: Holding = Holding::Readers;
    const ROLES: &'static [&'static str] = &["content"];
    const RETENTION: Option<u64> = None;
    const DELETION: Deletion = Deletion::Tombstone;
    const IMPORT: Import = Import::Nothing;
    type Value = Vec<u8>;

    fn encode(value: &Vec<u8>) -> Vec<u8> {
        value.clone()
    }

    fn decode(body: &[u8]) -> Result<Vec<u8>, String> {
        let value = json(body, "file")?;
        named(&value, "file")?;
        match (
            value.get("path").and_then(serde_json::Value::as_str),
            value.get("size").and_then(serde_json::Value::as_u64),
        ) {
            (Some(path), Some(_)) if !path.is_empty() => Ok(body.to_vec()),
            _ => Err("a skill's file record names its path and size".into()),
        }
    }

    /// The hub alone orders the stream: a file is its one object, as long as
    /// its record says, and a folder or an empty file is none.
    fn authorize(_actor: &Actor<'_>, _before: Option<&Entry>, after: &KindRecord) -> Result<(), String> {
        match &after.record.state {
            State::Gone => Ok(()),
            State::Is { body, objects } => {
                let value = json(Self::decode(body)?.as_slice(), "file")?;
                let size = value.get("size").and_then(serde_json::Value::as_u64).unwrap_or(0);
                let folder = value.get("dir").and_then(serde_json::Value::as_bool).unwrap_or(false);
                match objects.as_slice() {
                    [] if folder || size == 0 => Ok(()),
                    [content] if !folder && content.size == size => Ok(()),
                    _ => Err("a skill's file refers to its bytes, as long as it says, and a folder to none".into()),
                }
            }
        }
    }

    fn subscription(scope: &str, _stream: &str) -> String {
        format!("{SKILL_TREE}:{scope}")
    }
}
