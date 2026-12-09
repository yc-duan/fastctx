//! Skills found where a host keeps its own on one computer (`design-2`,
//! 4.6; `design-3`, 2): a source is such a place, used where it is and
//! never copied. A Claude Code login's `skills/` and `commands/`, a plugin it
//! has turned on, Codex's `~/.agents/skills` and `$CODEX_HOME/skills`, and a
//! folder the account names are sources. What a source holds is written only
//! by the computer it is on (`skill-source` records, one source split over
//! as many records as its list takes); which sources the account uses, which
//! of their skills it turned off, and which skills it picked one by one of
//! sources it does not use whole, are the account's own word
//! (`skill-sources`). A skill of a source is read on its computer.

use crate::MachineName;
use serde::{Deserialize, Serialize};

/// The record kind of what a source holds, one or more records a source.
pub const SOURCE_KIND: &str = "skill-source";
/// The record kind, and its one key, of which sources the account uses.
pub const SETTINGS_KIND: &str = "skill-sources";
pub const SETTINGS_KEY: &str = "settings";
/// The key, of the same kind, of the skills picked one by one. A record of
/// its own: a release that knows nothing of picks changes which sources are
/// used without losing them.
pub const PICKS_KEY: &str = "picks";

/// The most characters of what a skill is for that a source's list keeps;
/// the rest is read where the skill is.
pub const DESCRIPTION_KEPT: usize = 300;
/// The most bytes of one record of a source's list.
pub const PART_BYTES: usize = 56 * 1024;

/// One part of what a source on one computer holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// The source's own number: its computer's key, the account as opened,
    /// its kind and its place.
    pub id: String,
    /// The key of the computer it is on, which alone writes it.
    #[serde(default)]
    pub from: String,
    pub machine: MachineName,
    /// `claude`, `claude-plugin`, `codex` or `folder`.
    pub kind: String,
    /// Where it is, as its computer writes paths.
    pub location: String,
    /// What it is called where sources are listed.
    pub label: String,
    /// This part of its list, and how many parts there are.
    #[serde(default)]
    pub part: u32,
    #[serde(default = "one")]
    pub parts: u32,
    pub items: Vec<Item>,
}

fn one() -> u32 {
    1
}

/// A skill a source holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// The name its host calls it by.
    pub name: String,
    /// When it applies, cut to `DESCRIPTION_KEPT` characters.
    pub description: String,
    /// Its SKILL.md, or its command's file, under the source's place.
    pub path: String,
    /// Called by its name alone, never listed for a model to choose from
    /// (`disable-model-invocation`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_name: bool,
}

/// A source as it is listed: what it holds, every part together, and
/// whether the account uses it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    #[serde(flatten)]
    pub source: Source,
    pub enabled: bool,
}

/// Which sources the account uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The sources in use, by number.
    #[serde(default)]
    pub enabled: Vec<String>,
    /// The folders the account named as sources, each on its computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
    /// The skills of sources in use turned off, as `<source>/<name>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
}

/// The skills picked one by one, as `<source>/<name>`: each is used though
/// its source, as a whole, is not; what the source gains later is not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picks {
    #[serde(default)]
    pub on: Vec<String>,
}

/// A folder named as a source, on its computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub machine: MachineName,
    pub path: String,
}

/// Whether a model may choose the skill `text` writes for itself: not where
/// its front matter says it is called by its name alone
/// (`disable-model-invocation: true`, Codex's `allow_implicit_invocation:
/// false`).
pub fn chosen_freely(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return true;
    }
    let header: String =
        lines.take_while(|line| !matches!(line.trim_end(), "---" | "...")).map(|line| format!("{line}\n")).collect();
    let Ok(mapping) = serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(&header) else { return true };
    let flag = |key: &str| mapping.get(key).and_then(serde_yaml_ng::Value::as_bool);
    flag("disable-model-invocation") != Some(true) && flag("allow_implicit_invocation") != Some(false)
}

/// The record key of the part `part` of the source `id`.
pub fn key_of(id: &str, part: u32) -> String {
    if part == 0 { id.to_string() } else { format!("{id}.{part}") }
}

/// The source a record key is of.
pub fn id_of(key: &str) -> &str {
    key.split('.').next().unwrap_or(key)
}

/// `description` as a source's list keeps it: one line, at most
/// `DESCRIPTION_KEPT` characters.
pub fn kept(description: &str) -> String {
    let line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= DESCRIPTION_KEPT {
        return line;
    }
    format!("{}…", line.chars().take(DESCRIPTION_KEPT - 1).collect::<String>())
}

/// `items` in parts no record of which is past `PART_BYTES`, `outer` bytes
/// of each record being what it says besides its items; an item that could
/// fill a part alone is left out.
pub fn parted(items: Vec<Item>, outer: usize) -> Vec<Vec<Item>> {
    let room = PART_BYTES.saturating_sub(outer);
    let mut parts: Vec<Vec<Item>> = vec![Vec::new()];
    let mut bytes = 0;
    for item in items {
        let size = serde_json::to_vec(&item).map_or(0, |encoded| encoded.len()) + 1;
        if size > room / 4 {
            continue;
        }
        if bytes + size > room && !parts.last().is_some_and(Vec::is_empty) {
            parts.push(Vec::new());
            bytes = 0;
        }
        bytes += size;
        parts.last_mut().expect("a part").push(item);
    }
    parts
}

pub mod words {
    pub const NONE: &str = "no sources found yet on the account's computers";
    pub fn unknown(word: &str) -> String {
        format!("no source is found by {word}; `fastctx skill sources` lists them")
    }
    pub fn elsewhere(name: &str, machine: &str, path: &str) -> String {
        let quoted = format!("'{}'", path.replace('\'', "'\\''"));
        format!(
            "The skill {name} is on {machine}, at {path}. Read it there: `on {machine} fastctx view {quoted}`; its folder's other files are beside it."
        )
    }
}
