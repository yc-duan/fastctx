use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseCancel, NSModalResponseOK, NSOpenPanel};
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;

pub async fn pick(app: tauri::AppHandle, folder: bool) -> Result<Vec<PathBuf>, String> {
    let (answer, answered) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = answer.send(select(folder));
    })
    .map_err(|error| error.to_string())?;
    answered.await.map_err(|error| error.to_string())?
}

fn select(folder: bool) -> Result<Vec<PathBuf>, String> {
    let main = MainThreadMarker::new().ok_or("the file dialog requires the main thread")?;
    let panel = NSOpenPanel::openPanel(main);
    panel.setCanChooseFiles(!folder);
    panel.setCanChooseDirectories(folder);
    panel.setAllowsMultipleSelection(!folder);
    panel.setCanCreateDirectories(folder);
    match panel.runModal() {
        response if response == NSModalResponseCancel => Ok(Vec::new()),
        response if response == NSModalResponseOK => {
            let mut paths = Vec::new();
            for url in panel.URLs().iter() {
                if !url.isFileURL() {
                    return Err("the selection is not a local path".into());
                }
                let bytes = unsafe { std::ffi::CStr::from_ptr(url.fileSystemRepresentation().as_ptr()) }.to_bytes();
                paths.push(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)));
            }
            Ok(paths)
        }
        response => Err(format!("the file dialog ended with response {response}")),
    }
}
