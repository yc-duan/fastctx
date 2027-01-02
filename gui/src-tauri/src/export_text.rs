//! A Markdown export is built in small, sequential writes. Only the
//! completed file is handed to the device's native destination picker.

use crate::save_as::Outcome;
use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::io::Write;
use std::time::{Duration, Instant};
#[cfg(not(fastctx_editor))]
use tauri::Manager as _;
use tempfile::NamedTempFile;

const TEXT_BYTES: u64 = 512 << 20;
const LEFT_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub(crate) struct Exports {
    drafts: Mutex<HashMap<u32, Draft>>,
    generation: std::sync::atomic::AtomicU64,
}

struct Draft {
    file: NamedTempFile,
    size: u64,
    last: Instant,
}

impl Exports {
    /// A webview may be closed before it can discard a partial export.
    #[cfg(not(fastctx_editor))]
    pub(crate) fn reap(app: &crate::port::AppHandle) {
        let Some(exports) = app.try_state::<Self>() else { return };
        let mut drafts = exports.drafts.lock();
        exports.generation.fetch_add(1, std::sync::atomic::Ordering::Release);
        let expired = std::mem::take(&mut *drafts);
        drop(drafts);
        // On Android the first directory lookup calls back into the UI
        // thread, which is still inside the page-load notification here.
        let app = app.clone();
        crate::port::async_runtime::spawn_blocking(move || {
            drop(expired);
            if let Ok(cache) = app.path().app_cache_dir() {
                left_behind(&cache.join("exports"));
            }
        });
    }

    fn take(&self, id: u32) -> Result<Draft, String> {
        self.drafts.lock().remove(&id).ok_or_else(|| "this export has ended".into())
    }
}

/// Begin a file, or extend it at the position of the last successful write.
#[fastctx_gui_command::command]
pub(crate) async fn write_export(
    app: crate::port::AppHandle,
    exports: crate::port::State<'_, Exports>,
    id: Option<u32>,
    offset: u64,
    text: String,
) -> Result<u32, String> {
    let generation = exports.generation.load(std::sync::atomic::Ordering::Acquire);
    let existing = id.map(|key| exports.take(key)).transpose()?;
    let draft = tokio::task::spawn_blocking(move || {
        let mut draft = match existing {
            Some(draft) => draft,
            None => {
                let dir = crate::port::cache(&app)?.join("exports");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                left_behind(&dir);
                let file = tempfile::Builder::new()
                    .prefix("export-")
                    .suffix(".md")
                    .tempfile_in(dir)
                    .map_err(|e| e.to_string())?;
                Draft { file, size: 0, last: Instant::now() }
            }
        };
        if draft.size != offset {
            return Err("the export received its parts out of order".to_owned());
        }
        draft.size += text.len() as u64;
        if draft.size > TEXT_BYTES {
            return Err(format!("the text is over {} MiB", TEXT_BYTES >> 20));
        }
        draft.file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        draft.last = Instant::now();
        Ok(draft)
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut pending = exports.drafts.lock();
    if exports.generation.load(std::sync::atomic::Ordering::Acquire) != generation {
        return Err("the conversation window closed".into());
    }
    pending.retain(|_, old| old.last.elapsed() < LEFT_AFTER);
    let id = match id {
        Some(key) => key,
        None => loop {
            let key = u32::from_le_bytes(fastctx_net::sign::random().map_err(|e| e.to_string())?);
            if !pending.contains_key(&key) {
                break key;
            }
        },
    };
    pending.insert(id, draft);
    Ok(id)
}

/// Drop an interrupted export or save it once its final length is known.
#[fastctx_gui_command::command]
pub(crate) async fn export_text(
    app: crate::port::AppHandle,
    window: crate::port::WebviewWindow,
    exports: crate::port::State<'_, Exports>,
    id: u32,
    size: u64,
    suggested_name: Option<String>,
) -> Result<Outcome, String> {
    let draft = exports.take(id)?;
    let Some(name) = suggested_name else { return Ok(Outcome::Cancelled) };
    if draft.size != size || draft.file.as_file().metadata().map_err(|e| e.to_string())?.len() != size {
        return Err("the export is incomplete".into());
    }
    let path = draft.file.into_temp_path();
    let outcome = crate::save_as::save(app, window, path.to_string_lossy().into_owned(), name).await;
    drop(path);
    Ok(outcome)
}

/// Lets go what saves that never ended left in `dir` a day ago or more.
pub(crate) fn left_behind(dir: &std::path::Path) {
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
