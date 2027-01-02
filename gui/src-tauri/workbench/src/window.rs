//! State owned by one editor page, discarded as a unit on reload. Native
//! pickers are answered by the extension host, not by webview messages.

use crate::{Shell, connection::Connection, pipe::Output, port::Webview};
use fastctx_platform::sync::Mutex;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::oneshot;

pub struct Page {
    pub shell: Shell,
    pub handle: Webview,
    pub uploads: crate::page_upload::Uploads,
    pub sessions: crate::remote_world::Sessions,
    pub listing: crate::legacy_jobs::Listing,
    pub exports: crate::export_text::Exports,
}

impl Page {
    pub fn open(connection: Connection, out: Output, epoch: u64, cache: PathBuf) -> Self {
        let handle = Webview { epoch, out, dialogs: Default::default(), cache: Arc::new(cache) };
        Self {
            shell: Shell::new(connection),
            handle,
            uploads: Default::default(),
            sessions: Default::default(),
            listing: Default::default(),
            exports: Default::default(),
        }
    }
    pub fn close(&self, documents: bool) {
        self.handle.dialogs.waiting.lock().clear();
        if documents {
            self.shell.held_reads.release_all();
            return;
        }
        self.uploads.close_page();
        self.shell.close_page();
    }
}

type Choice = Result<Vec<PathBuf>, String>;
#[derive(Default)]
pub struct Dialogs {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<Choice>>>,
}

impl Dialogs {
    pub fn chosen(&self, id: u64, paths: Vec<PathBuf>, error: Option<String>) {
        if let Some(reply) = self.waiting.lock().remove(&id) {
            let result = if let Some(why) = error {
                Err(why)
            } else if paths.iter().all(|p| p.is_absolute()) {
                Ok(paths)
            } else {
                Err("A native selection must be on this computer.".into())
            };
            let _ = reply.send(result);
        }
    }
}

impl Webview {
    async fn choose(&self, kind: &'static str, name: Option<String>) -> Choice {
        let id = self.dialogs.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        {
            let mut waiting = self.dialogs.waiting.lock();
            if !waiting.is_empty() {
                return Err("A file dialog is already open.".into());
            }
            waiting.insert(id, tx);
        }
        self.out.post(self.epoch, id, "dialog", serde_json::json!({ "kind": kind, "name": name }))?;
        rx.await.map_err(|_| "The editor closed the picker.".to_owned())?
    }

    pub async fn save(&self, name: String) -> Result<Option<PathBuf>, String> {
        Ok(self.choose("save", Some(name)).await?.into_iter().next())
    }

    pub async fn pick(&self, folder: bool) -> Choice {
        self.choose(if folder { "folder" } else { "files" }, None).await
    }
}
