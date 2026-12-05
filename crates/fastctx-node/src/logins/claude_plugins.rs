//! The plugins a Claude Code login turned on in its settings, each where
//! its plugin registry says it is installed, with its manifest: read from
//! disk only, nothing run.

use fastctx_platform::disk;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

pub(crate) struct Plugin {
    pub name: String,
    pub root: PathBuf,
    /// Its `.claude-plugin/plugin.json`; null where it has none.
    pub manifest: Value,
}

/// The JSON file at `path`, where it is one.
pub(crate) fn json(path: &Path) -> Option<Value> {
    let bytes = disk::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The plugins `login` turned on, as its registry places them.
pub(crate) fn enabled(login: &Path) -> Vec<Plugin> {
    let Some(settings) = json(&login.join("settings.json")) else { return Vec::new() };
    let Some(registry) = json(&login.join("plugins").join("installed_plugins.json")) else { return Vec::new() };
    let Some(on) = settings["enabledPlugins"].as_object() else { return Vec::new() };
    let mut found = Vec::new();
    for (key, enabled) in on {
        if enabled.as_bool() != Some(true) {
            continue;
        }
        // Version 2 lists the installs of a plugin, version 1 names one.
        let installs = &registry["plugins"][key];
        let install = match installs {
            Value::Array(all) => all.iter().find(|one| one["scope"].as_str().is_none_or(|scope| scope == "user")),
            Value::Object(_) => Some(installs),
            _ => None,
        };
        let Some(root) = install.and_then(|install| install["installPath"].as_str()).map(PathBuf::from) else {
            continue;
        };
        let manifest = json(&root.join(".claude-plugin").join("plugin.json")).unwrap_or(Value::Null);
        let name = manifest["name"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| key.split('@').next().unwrap_or(key).to_string());
        found.push(Plugin { name, root, manifest });
    }
    found
}

/// `path` under the plugin's root, never outside it.
pub(crate) fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let path = root.join(path.trim_start_matches("./"));
    (path.starts_with(root) && !path.components().any(|part| matches!(part, Component::ParentDir))).then_some(path)
}
