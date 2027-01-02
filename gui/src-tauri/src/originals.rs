//! Open, retrieve or save files using the current user and the native picker.

use super::*;

/// A text file on a machine, or a piece of it, read for the user. A read
/// goes on through breaks; the page names it `read` to let go of it, and
/// is told how it goes down `progress` (`held_reads`).
#[fastctx_gui_command::command]
pub(crate) async fn read_text(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    path: String,
    range: fastctx_types::file_read::FileRange,
    read: Option<String>,
    progress: Option<crate::port::ipc::JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<reading::TextRead, String> {
    let machine = machine(machine_name)?;
    let world = shell.world();
    let reading = reading::read_text(&world, machine, path, range, held_reads::channel(&webview, progress));
    shell.held_reads.hold(read, reading).await.unwrap_or_else(|| Err(held_reads::LET_GO.into()))
}

/// A file on a machine, whole, as bytes for the page to show as it is.
#[fastctx_gui_command::command]
pub(crate) async fn read_bytes(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    path: String,
    read: Option<String>,
    progress: Option<crate::port::ipc::JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<reading::BytesRead, String> {
    let machine = machine(machine_name)?;
    let world = shell.world();
    let reading = reading::read_bytes(&world, machine, path, held_reads::channel(&webview, progress));
    shell.held_reads.hold(read, reading).await.unwrap_or_else(|| Err(held_reads::LET_GO.into()))
}

/// Streams an original file into this device's cache for an external app.
#[fastctx_gui_command::command]
pub(crate) async fn fetch_file(
    app: crate::port::AppHandle,
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    path: String,
    read: Option<String>,
    progress: Option<crate::port::ipc::JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<String, String> {
    let world = shell.world();
    let cache = match world.cache() {
        Some(cache) => cache.root().join("files"),
        None => crate::port::cache(&app)?,
    };
    let machine = machine(machine_name)?;
    let fetching = local_files::fetch(&world, machine, path, &cache, held_reads::channel(&webview, progress));
    shell.held_reads.hold(read, fetching).await.unwrap_or_else(|| Err(held_reads::LET_GO.into()))
}

/// Lets go of a file read the page no longer wants.
#[crate::port::command]
pub(crate) fn cancel_read(shell: crate::port::State<'_, Shell>, read: String) {
    shell.held_reads.release(&read);
}

#[fastctx_gui_command::command]
pub(crate) async fn thumbnail(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    path: String,
    max: u32,
) -> Result<fastctx_types::thumbnail::Thumbnail, String> {
    shell
        .world()
        .thumbnail(machine(machine_name)?, fastctx_types::thumbnail::ThumbnailRequest { path, max })
        .await
        .map_err(|error| error.to_string())
}

#[fastctx_gui_command::command]
pub(crate) async fn thumbnail_attachment(
    shell: crate::port::State<'_, Shell>,
    attachment: fastctx_types::attachments::AttachmentSource,
    max: u32,
) -> Result<fastctx_types::thumbnail::Thumbnail, attachment_files::Failure> {
    shell.world().thumbnail_attachment(attachment, max).await.map_err(attachment_files::Failure::from)
}

#[fastctx_gui_command::command]
pub(crate) async fn fetch_attachment(
    app: crate::port::AppHandle,
    shell: crate::port::State<'_, Shell>,
    attachment: fastctx_types::attachments::AttachmentSource,
    read: Option<String>,
    progress: Option<crate::port::ipc::JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<attachment_files::Fetched, attachment_files::Failure> {
    let world = shell.world();
    let fetching = async {
        // Kept by its bytes where this device keeps what it views: opened
        // again, it is not fetched again.
        let mut progress = held_reads::channel(&webview, progress);
        let kept = world
            .kept_original(attachment.clone(), |reading| held_reads::tell(reading, progress.take()))
            .await
            .map_err(attachment_files::Failure::from)?;
        if let Some((path, file)) = kept {
            return Ok(attachment_files::Fetched { path: path.to_string_lossy().into_owned(), file });
        }
        let cache = crate::port::cache(&app).map_err(|error| attachment_files::Failure::failed(error.to_string()))?;
        attachment_files::fetch(&world, attachment, &cache, progress).await
    };
    shell
        .held_reads
        .hold(read, fetching)
        .await
        .unwrap_or_else(|| Err(attachment_files::Failure::failed(held_reads::LET_GO.into())))
}

/// Select a destination on this device and copy a local file there.
#[fastctx_gui_command::command]
pub(crate) async fn save_as(
    app: crate::port::AppHandle,
    window: crate::port::WebviewWindow,
    path: String,
    suggested_name: String,
) -> save_as::Outcome {
    save_as::save(app, window, path, suggested_name).await
}

/// The system's own folder picker on this computer; none when the user
/// cancelled it.
#[fastctx_gui_command::command]
pub(crate) async fn pick_folder(
    app: crate::port::AppHandle,
    window: crate::port::WebviewWindow,
) -> Result<Option<std::path::PathBuf>, String> {
    folder_picker::pick(app, window).await
}

/// A file's metadata and bytes in one binary IPC response.
#[fastctx_gui_command::command]
pub(crate) async fn read_binary(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    path: String,
    read: Option<String>,
    progress: Option<crate::port::ipc::JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<crate::port::ipc::Response, String> {
    let machine = machine(machine_name)?;
    let world = shell.world();
    let reading = binary_reading::read_binary(&world, machine, path, held_reads::channel(&webview, progress));
    shell.held_reads.hold(read, reading).await.unwrap_or_else(|| Err(held_reads::LET_GO.into()))
}
