//! What this computer's terminal interface keeps of its own choices, beside
//! the World, as the graphical interface keeps its theme in its own storage:
//! the theme chosen, whether only plain letters are drawn, the model and
//! effort last chosen for each agent, and the conversations last read with
//! only what was said, in `tui.json` in fastctx's folder.
//! None chosen, the theme follows the system and the drawing characters are
//! used.

use std::path::PathBuf;

use crate::design::Theme;

/// Where it is kept: found once, as finding fastctx's folder looks about.
fn path() -> Option<PathBuf> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| fastctx_install::apply::Places::here().ok().map(|places| places.root.join("tui.json"))).clone()
}

/// What is kept, as it is; empty where nothing is.
fn kept() -> serde_json::Map<String, serde_json::Value> {
    let read = path().and_then(|path| std::fs::read_to_string(path).ok());
    match read.and_then(|text| serde_json::from_str(&text).ok()) {
        Some(serde_json::Value::Object(kept)) => kept,
        _ => serde_json::Map::new(),
    }
}

/// Keeps `value` under `key`, none taking it away; nothing kept, no file.
fn keep(key: &str, value: Option<serde_json::Value>) -> std::io::Result<()> {
    let path = path().ok_or_else(|| std::io::Error::other("fastctx's folder is not known here"))?;
    let mut kept = kept();
    match value {
        Some(value) => kept.insert(key.to_string(), value),
        None => kept.remove(key),
    };
    if kept.is_empty() {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    std::fs::write(path, format!("{}\n", serde_json::Value::Object(kept)))
}

/// The theme chosen on this computer; none where it follows the system.
pub fn theme() -> Option<Theme> {
    Theme::of(kept().get("theme")?.as_str()?)
}

/// Keeps `theme` as chosen, or lets the theme follow the system again.
pub fn set_theme(theme: Option<Theme>) -> std::io::Result<()> {
    keep("theme", theme.map(|theme| serde_json::json!(theme.tag())))
}

/// Whether only plain letters are drawn, as chosen on this computer.
pub fn plain() -> bool {
    kept().get("plain").and_then(serde_json::Value::as_bool).unwrap_or(false)
}

pub fn set_plain(plain: bool) -> std::io::Result<()> {
    keep("plain", plain.then_some(serde_json::json!(true)))
}

/// What was last chosen on this computer for `agent`'s `what` (`model`,
/// `effort`), on the new conversation page or in any conversation.
pub fn last(agent: &str, what: &str) -> Option<String> {
    kept().get(&format!("{what}.{agent}"))?.as_str().map(str::to_string)
}

pub fn set_last(agent: &str, what: &str, value: &str) {
    // Not kept, the next new conversation starts as it would have.
    let _ = keep(&format!("{what}.{agent}"), Some(serde_json::json!(value)));
}

/// Whether the conversation at `address` (`resident@machine`) was last read
/// on this computer with only what was said, as the graphical interface
/// keeps it for each conversation.
pub fn said_only(address: &str) -> bool {
    kept().get(&format!("view.{address}")).and_then(serde_json::Value::as_str) == Some("said")
}

pub fn set_said_only(address: &str, said_only: bool) {
    // Not kept, the conversation opens with every step next time.
    let _ = keep(&format!("view.{address}"), said_only.then(|| serde_json::json!("said")));
}
