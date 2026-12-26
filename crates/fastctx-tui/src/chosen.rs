//! What this computer's terminal interface keeps of its own choices, beside
//! the World, as the graphical interface keeps its theme in its own storage:
//! the theme chosen, whether only plain letters are drawn, the model and
//! effort last chosen for each agent, and the conversations last read with
//! only what was said, alongside the highest opened TUI version in `tui.json`.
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

type Choices = serde_json::Map<String, serde_json::Value>;

/// Serialize updates across terminal windows. Never replace unreadable preferences.
fn change(edit: impl FnOnce(&mut Choices) -> bool) -> std::io::Result<bool> {
    let path = path().ok_or_else(|| std::io::Error::other("fastctx's folder is not known here"))?;
    let _lock = fastctx_platform::FileLock::try_acquire(&path.with_extension("lock"))?
        .ok_or_else(|| std::io::Error::other("another terminal is updating its preferences"))?;
    let mut choices: Choices = fastctx_install::renewal::read_json(&path)?.unwrap_or_default();
    if !edit(&mut choices) {
        return Ok(false);
    }
    fastctx_install::renewal::write_json(&path, &choices)?;
    Ok(true)
}

fn keep(key: &str, value: Option<serde_json::Value>) -> std::io::Result<()> {
    change(|choices| {
        if choices.get(key) == value.as_ref() {
            return false;
        }
        match value {
            Some(value) => choices.insert(key.to_string(), value),
            None => choices.remove(key),
        };
        true
    })?;
    Ok(())
}

/// A new terminal starts at its own version. Older binaries never lower the mark.
pub(crate) fn upgraded() -> std::io::Result<bool> {
    use fastctx_types::update::release;
    let Some(current) = release(crate::whats_new::VERSION) else { return Ok(false) };
    let mut upgrade = false;
    change(|choices| {
        let before = choices.get("version").and_then(|v| v.as_str()).and_then(release);
        if before.as_ref().is_some_and(|version| version >= &current) {
            return false;
        }
        upgrade = before.is_some();
        choices.insert("version".into(), serde_json::json!(crate::whats_new::VERSION));
        true
    })?;
    Ok(upgrade)
}

/// The theme chosen on this computer; none where it follows the system.
pub fn theme() -> Option<Theme> {
    Theme::of(kept().get("theme")?.as_str()?)
}

/// Keeps `theme` as chosen, or lets the theme follow the system again.
pub fn set_theme(theme: Option<Theme>) -> std::io::Result<()> {
    keep("theme", theme.map(|theme| serde_json::json!(theme.tag())))
}

// Read the preference once, not on every keystroke and frame.
static MODIFIED_SEND: std::sync::LazyLock<std::sync::atomic::AtomicBool> = std::sync::LazyLock::new(|| {
    std::sync::atomic::AtomicBool::new(
        kept().get("modified_send").and_then(serde_json::Value::as_bool).unwrap_or(false),
    )
});

pub(crate) fn modified_send() -> bool {
    MODIFIED_SEND.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn set_modified_send(value: bool) -> std::io::Result<()> {
    keep("modified_send", value.then_some(serde_json::json!(true)))?;
    MODIFIED_SEND.store(value, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

pub(crate) fn message_keys() -> (&'static str, &'static str) {
    if modified_send() { ("Ctrl+Enter", "Enter") } else { ("Enter", "Ctrl+J") }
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
