//! A text the page made, such as a conversation as Markdown, saved where the
//! user chooses on this device: written to a file in the app's own cache,
//! then handed to the system's destination picker as any file saved from
//! the app is (`save_as`), and let go once saved or not.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tauri::Manager as _;

/// The longest text saved this way.
const TEXT_BYTES: usize = 512 << 20;
/// Files a save that never ended left behind are let go after this long.
const LEFT_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

pub async fn export(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    text: String,
    suggested_name: String,
) -> crate::save_as::Outcome {
    let path = match written(&app, &text) {
        Ok(path) => path,
        Err(reason) => return crate::save_as::Outcome::Failed { reason },
    };
    drop(text);
    let outcome = crate::save_as::save(app, window, path.to_string_lossy().into_owned(), suggested_name).await;
    let _ = std::fs::remove_file(&path);
    outcome
}

/// The text in a file of its own in the cache, which holds no other.
fn written(app: &tauri::AppHandle, text: &str) -> Result<PathBuf, String> {
    if text.len() > TEXT_BYTES {
        return Err(format!("the text is over {} MiB", TEXT_BYTES >> 20));
    }
    let dir = app.path().app_cache_dir().map_err(|error| error.to_string())?.join("exports");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    left_behind(&dir);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let path = dir.join(format!("export-{}-{}.md", std::process::id(), now.as_nanos()));
    std::fs::write(&path, text.as_bytes()).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Lets go what saves that never ended left in `dir` a day ago or more.
fn left_behind(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > LEFT_AFTER);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
