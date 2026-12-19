//! Stage the ZIP locally. Preparation shares the window's cancellation
//! registry, while the native destination picker owns the final decision.

use fastctx_client::archive::{self, Source};
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{Manager as _, ipc::Channel};

use crate::{Shell, save_as::Outcome};

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Update {
    Preparing { id: u64, done: usize, total: usize },
    Saving,
}

#[fastctx_gui_command::command]
pub(crate) async fn export_archive(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    shell: tauri::State<'_, Shell>,
    source: Source,
    progress: Channel<Update>,
) -> Result<Outcome, String> {
    let page = shell.page.load(Ordering::Relaxed);
    let id = shell.next.fetch_add(1, Ordering::Relaxed);
    let world = shell.world();
    let filename = source.filename();
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("exports");
    let (done, reply) = tokio::sync::oneshot::channel();
    let channel = progress.clone();
    shell.follow(page, id, async move {
        if channel.send(Update::Preparing { id, done: 0, total: 0 }).is_err() {
            return;
        }
        let result = async {
            let dir = fastctx_platform::task::blocking(move || {
                std::fs::create_dir_all(&dir)?;
                crate::export_text::left_behind(&dir);
                Ok::<_, std::io::Error>(dir)
            })
            .await?;
            archive::prepare(&world, source, dir, |at| {
                let _ = channel.send(Update::Preparing { id, done: at.done, total: at.total });
            })
            .await
        }
        .await;
        let _ = done.send(result);
    })?;
    let Ok(prepared) = reply.await else { return Ok(Outcome::Cancelled) };
    let archive = prepared.map_err(|error| error.to_string())?;
    if shell.page.load(Ordering::Relaxed) != page || progress.send(Update::Saving).is_err() {
        return Ok(Outcome::Cancelled);
    }
    let path = archive.file.into_temp_path();
    let saved = crate::save_as::save(app, window, path.to_string_lossy().into_owned(), filename).await;
    drop(path);
    Ok(saved)
}
