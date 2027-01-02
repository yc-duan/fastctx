//! Window-specific handles for shared frontend commands.
use tauri::Manager as _;
pub(crate) use tauri::{AppHandle, State, Webview, WebviewWindow, async_runtime, command, ipc};

pub(crate) fn cache(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_cache_dir().map_err(|error| error.to_string())
}
