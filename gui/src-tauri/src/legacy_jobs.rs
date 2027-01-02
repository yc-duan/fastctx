//! Recovery is a local desktop operation. The frontend receives no file
//! handles and cannot supply a source path.

use fastctx_install::upgrade::history;
use fastctx_platform::sync::Mutex;
use serde::Serialize;
use std::sync::Arc;

/// A page change uses the same ordering as the first page. Preview and
/// export independently resolve the selected id against the filesystem.
#[derive(Default)]
pub(crate) struct Listing(Mutex<Option<(String, Arc<history::Inventory>)>>);

#[fastctx_gui_command::command]
pub(crate) async fn retained_jobs_close(index: crate::port::State<'_, Listing>, listing: String) -> Result<(), String> {
    let mut held = index.0.lock();
    if held.as_ref().is_some_and(|(id, _)| id == &listing) {
        let old = held.take();
        drop(held);
        drop(old);
    }
    Ok(())
}

#[derive(Serialize)]
pub(crate) struct Page {
    total: usize,
    problems: usize,
    jobs: Vec<history::Job>,
}

#[fastctx_gui_command::command]
pub(crate) async fn retained_jobs(
    index: crate::port::State<'_, Listing>,
    offset: Option<usize>,
    listing: Option<String>,
) -> Result<Page, String> {
    let Some(from) = offset else {
        let found = tokio::task::spawn_blocking(history::available).await.map_err(|e| e.to_string())?;
        return Ok(Page { total: usize::from(found), problems: 0, jobs: Vec::new() });
    };
    let previous =
        index.0.lock().as_ref().filter(|(id, _)| Some(id) == listing.as_ref()).map(|(_, inventory)| inventory.clone());
    let inventory = if let Some(previous) = previous {
        previous
    } else {
        let fresh = tokio::task::spawn_blocking(history::local_brief)
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let fresh = Arc::new(fresh);
        if let Some(id) = listing {
            let old = index.0.lock().replace((id, fresh.clone()));
            drop(old);
        }
        fresh
    };
    let total = inventory.jobs.len();
    let jobs = inventory.jobs.iter().skip(from).take(32).cloned().collect();
    Ok(Page { total, problems: inventory.problems.len(), jobs })
}

#[fastctx_gui_command::command]
pub(crate) async fn retained_output(selector: String) -> Result<history::Preview, String> {
    tokio::task::spawn_blocking(move || {
        history::local_job(&selector).and_then(|job| job.preview()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[fastctx_gui_command::command]
pub(crate) async fn export_retained_output(
    app: crate::port::AppHandle,
    window: crate::port::WebviewWindow,
    selector: String,
) -> Result<Option<bool>, String> {
    let job = tokio::task::spawn_blocking(move || history::local_job(&selector).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())??;
    let Some(path) = crate::save_as::choose(app, window, format!("fastctx-{}.log", job.id)).await? else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || job.save(&path).map(Some).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
