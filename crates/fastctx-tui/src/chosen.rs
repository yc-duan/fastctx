//! What this computer's terminal interface keeps of its own choices, beside
//! the World, as the graphical interface keeps its theme in its own storage:
//! the theme chosen, in `tui.json` in fastctx's folder. None chosen, the
//! theme follows the system.

use std::path::PathBuf;

use crate::design::Theme;

fn path() -> Option<PathBuf> {
    fastctx_install::apply::Places::here().ok().map(|places| places.root.join("tui.json"))
}

/// The theme chosen on this computer; none where it follows the system.
pub fn theme() -> Option<Theme> {
    let text = std::fs::read_to_string(path()?).ok()?;
    let kept: serde_json::Value = serde_json::from_str(&text).ok()?;
    Theme::of(kept.get("theme")?.as_str()?)
}

/// Keeps `theme` as chosen, or lets the theme follow the system again.
pub fn set_theme(theme: Option<Theme>) -> std::io::Result<()> {
    let path = path().ok_or_else(|| std::io::Error::other("fastctx's folder is not known here"))?;
    match theme {
        Some(theme) => {
            let kept = serde_json::json!({ "theme": theme.tag() });
            std::fs::write(path, format!("{kept}\n"))
        }
        None => match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}
