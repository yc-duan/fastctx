//! System dialogs for one local folder or multiple attachments.

use std::path::PathBuf;

#[cfg(all(not(fastctx_editor), target_os = "linux"))]
mod linux;
#[cfg(all(not(fastctx_editor), target_os = "macos"))]
mod macos;
#[cfg(all(not(fastctx_editor), windows))]
mod windows;

pub async fn pick(app: crate::port::AppHandle, window: crate::port::WebviewWindow) -> Result<Option<PathBuf>, String> {
    Ok(select(app, window, true).await?.into_iter().next())
}

async fn select(
    _app: crate::port::AppHandle,
    _window: crate::port::WebviewWindow,
    _folder: bool,
) -> Result<Vec<PathBuf>, String> {
    #[cfg(all(not(fastctx_editor), windows))]
    {
        windows::pick(_window, _folder).await
    }
    #[cfg(all(not(fastctx_editor), target_os = "linux"))]
    {
        linux::pick(_folder).await
    }
    #[cfg(all(not(fastctx_editor), target_os = "macos"))]
    {
        macos::pick(_app, _folder).await
    }
    #[cfg(fastctx_editor)]
    {
        _window.pick(_folder).await
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Err("this device has no desktop picker".into())
    }
}

#[cfg(desktop)]
#[derive(serde::Serialize)]
pub(crate) struct Selected {
    name: String,
    document: String,
    size: u64,
    #[serde(rename = "type")]
    mime: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<String>,
}

/// Only a small preview of an image may cross
/// the bridge; the actual file is opened by the native uploader.
#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn pick_attachments(
    app: crate::port::AppHandle,
    window: crate::port::WebviewWindow,
    shell: crate::port::State<'_, crate::Shell>,
) -> Result<Vec<Selected>, String> {
    let paths = select(app, window, false).await?;
    let world = shell.world();
    let mut selections = Vec::new();
    let mut budget = 1024 * 1024;
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Err("the selected name is not valid Unicode".into());
        };
        let document = path.to_str().ok_or("the selected path is not valid Unicode")?.to_owned();
        let stat = tokio::fs::metadata(&path).await.map_err(|e| format!("{}: {e}", path.display()))?;
        if !stat.is_file() {
            return Err(format!("{name} is not a regular file"));
        }
        let mime = fastctx_client::attachments::media_type_of(name).to_owned();
        let mut preview = None;
        if budget > 0 && mime.starts_with("image/") && world.device().is_none() {
            let ask = fastctx_types::thumbnail::ThumbnailRequest { path: document.clone(), max: 260 };
            if let Ok(small) = world.thumbnail(None, ask).await
                && small.base64.len() <= budget
            {
                budget -= small.base64.len();
                preview = Some(format!("data:{};base64,{}", small.mime, small.base64));
            }
        }
        selections.push(Selected { name: name.into(), document, size: stat.len(), mime, preview });
    }
    Ok(selections)
}
