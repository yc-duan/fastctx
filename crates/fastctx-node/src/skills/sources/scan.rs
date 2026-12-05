//! What the sources on this computer hold, read from disk as their hosts lay
//! them out (`fastctx_types::skill_sources`): read only, nothing run, nothing
//! asked of the network. A Claude Code login's `skills/<name>/SKILL.md` and
//! `commands/**.md`, the plugins its settings turned on as its plugin
//! registry places them, Codex's `~/.agents/skills` and `$CODEX_HOME/skills`,
//! and the folders the account named. A place that cannot be read is no
//! source; a file that cannot be read is no skill.

use fastctx_platform::disk;
use fastctx_types::skill_sources::{Item, kept};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The most of a skill's file read for what it says of itself.
const READ_MOST: u64 = 1024 * 1024;
/// The most skills one source lists.
const ITEMS_MOST: usize = 2000;
/// How deep a source's commands are looked for.
const DEPTH: usize = 4;
/// The most characters of a skill's name kept.
const NAME_MOST: usize = 200;

/// A source found on this computer.
pub(super) struct Found {
    pub kind: &'static str,
    pub location: PathBuf,
    pub label: String,
    pub items: Vec<Item>,
}

/// The sources on this computer: each of the Claude Code logins `claude`
/// with the plugins it turned on, each of the Codex logins `codex` and the
/// skills Codex reads under `home`, and the folders named.
pub(super) fn sources(claude: &[PathBuf], codex: &[PathBuf], home: &Path, folders: &[PathBuf]) -> Vec<Found> {
    let mut found = Vec::new();
    for login in claude {
        let mut items = Vec::new();
        skills_in(&login.join("skills"), login, "", &mut items);
        commands_in(&login.join("commands"), login, "", &mut items, 0);
        found.push(Found {
            kind: "claude",
            location: login.clone(),
            label: format!("Claude Code {}", crate::world::native(login)),
            items,
        });
        found.extend(plugins(login));
    }
    let mut codex_places: Vec<PathBuf> = vec![home.join(".agents").join("skills")];
    codex_places.extend(codex.iter().map(|login| login.join("skills")));
    let mut seen = BTreeSet::new();
    for place in codex_places {
        if !seen.insert(place.clone()) {
            continue;
        }
        let mut items = Vec::new();
        skills_in(&place, &place, "", &mut items);
        if items.is_empty() && !disk::is_dir(&place) {
            continue;
        }
        found.push(Found {
            kind: "codex",
            label: format!("Codex {}", crate::world::native(&place)),
            location: place,
            items,
        });
    }
    for folder in folders {
        let mut items = Vec::new();
        skills_in(folder, folder, "", &mut items);
        found.push(Found { kind: "folder", location: folder.clone(), label: crate::world::native(folder), items });
    }
    for source in &mut found {
        source.items.sort_by(|a, b| a.name.cmp(&b.name));
        source.items.dedup_by(|a, b| a.name == b.name);
        source.items.truncate(ITEMS_MOST);
    }
    found
}

/// The plugins the Claude Code login `login` turned on, with their skills
/// and commands.
fn plugins(login: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    for plugin in crate::logins::claude_plugins::enabled(login) {
        let (name, root, manifest) = (plugin.name, plugin.root, plugin.manifest);
        let prefix = format!("{name}:");
        let mut items = Vec::new();
        for dir in places(&root, &manifest["skills"], "skills") {
            skills_in(&dir, &root, &prefix, &mut items);
        }
        for dir in places(&root, &manifest["commands"], "commands") {
            commands_in(&dir, &root, &prefix, &mut items, 0);
        }
        found.push(Found { kind: "claude-plugin", location: root, label: format!("Claude Code plugin {name}"), items });
    }
    found
}

/// The folders of a plugin's kind of component: its own, and those its
/// manifest names, under its root.
fn places(root: &Path, named: &Value, own: &str) -> Vec<PathBuf> {
    let mut places = vec![root.join(own)];
    let named: Vec<&str> = match named {
        Value::String(one) => vec![one.as_str()],
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    for path in named {
        // Never a place outside the plugin's root.
        if let Some(path) = crate::logins::claude_plugins::inside(root, path)
            && !places.contains(&path)
        {
            places.push(path);
        }
    }
    places
}

/// The skills of `dir`, each `<name>/SKILL.md`, their paths under `root`.
fn skills_in(dir: &Path, root: &Path, prefix: &str, items: &mut Vec<Item>) {
    let Ok(entries) = disk::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let folder = entry.file_name().to_string_lossy().to_string();
        if folder.starts_with('.') || !disk::is_dir(entry.path()) {
            continue;
        }
        let file = entry.path().join("SKILL.md");
        let Some(text) = text_of(&file) else { continue };
        let said = fastctx_types::skill_tree::said(&text);
        let name = if said.title.is_empty() { folder } else { said.title.clone() };
        items.push(item(format!("{prefix}{name}"), &said.description, &file, root, &text));
    }
}

/// The old commands of `dir`, each a Markdown file, named for its file.
fn commands_in(dir: &Path, root: &Path, prefix: &str, items: &mut Vec<Item>, depth: usize) {
    if depth > DEPTH {
        return;
    }
    let Ok(entries) = disk::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if disk::is_dir(&path) {
            commands_in(&path, root, prefix, items, depth + 1);
            continue;
        }
        let Some(stem) = name.strip_suffix(".md") else { continue };
        let Some(text) = text_of(&path) else { continue };
        let said = fastctx_types::skill_tree::said(&text);
        items.push(item(format!("{prefix}{stem}"), &said.description, &path, root, &text));
    }
}

fn item(name: String, description: &str, file: &Path, root: &Path, text: &str) -> Item {
    let path = file.strip_prefix(root).unwrap_or(file).to_string_lossy().replace('\\', "/");
    // A name a heading gives is cut to a line of reasonable length.
    let name: String = name.chars().take(NAME_MOST).collect();
    Item { name, description: kept(description), path, by_name: !fastctx_types::skill_sources::chosen_freely(text) }
}

fn text_of(path: &Path) -> Option<String> {
    let metadata = disk::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > READ_MOST {
        return None;
    }
    String::from_utf8(disk::read(path).ok()?).ok()
}
