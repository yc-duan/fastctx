// Common to both native entry points. Each owns one set of readers,
// watches and in-flight files, closed together when its page goes away.
mod account_notice;
mod accounts;
mod background;
mod book;
mod collab;
mod collaboration;
mod composer;
mod composer_documents;
mod composer_legacy_input;
mod conversations;
mod data;
mod diagnostics;
#[cfg(desktop)]
mod doctor;
mod features;
mod goals;
mod held_events;
mod history;
mod history_switch;
mod hub_moving;
#[cfg(desktop)]
mod installation;
mod item_details;
mod kept;
mod layers;
#[cfg(desktop)]
mod local_service;
mod memories;
mod originals;
mod plan;
mod profile;
mod projects;
mod requests;
mod skills;
mod storage_watch;
mod sync_status;
mod topics;
mod transcript;
mod turn_commands;
mod world_watch;

mod attachment_files;
mod binary_reading;
mod computer_use;
#[cfg(desktop)]
mod conversation_checks;
mod conversation_files;
mod conversation_usage;
mod conversation_watch;
mod export_archive;
mod export_text;
mod folder_picker;
#[cfg(desktop)]
mod founding;
mod held_reads;
#[cfg(desktop)]
mod legacy_jobs;
mod line_reading;
#[cfg(target_os = "linux")]
mod linux_service;
mod local_files;
mod logins;
mod names;
mod page_upload;
mod reading;
#[cfg(desktop)]
mod remote_world;
#[cfg(desktop)]
mod renewal;
mod replica_reads;
mod replica_search;
#[cfg(desktop)]
mod retention;
mod risk;
mod save_as;
#[cfg(desktop)]
mod setup;
mod uploading;
mod watch_delivery;

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::port::async_runtime::JoinHandle;
use crate::port::ipc::Channel;
#[cfg(not(target_os = "android"))]
use fastctx_client::Conversation;
use fastctx_client::World;
use fastctx_panel::replica;
use fastctx_types::file_search::{FileSearchReply, FileSearchRequest};
use fastctx_types::management::{Managed, Management};
use fastctx_types::project::{MapView, Record, RecordFields, Stamp};
use fastctx_types::residents::Landed;
use fastctx_types::session::control::{Control, Controlled, Offers};
use fastctx_types::town::{LookedUp, WorldWho};
use fastctx_types::{Address, ResidentId, TownName};
use serde::Serialize;

use fastctx_panel::{NotWatched, Piece, epoch_ms};

struct Shell {
    connection: connection::Connection,
    watches: Arc<Mutex<HashMap<u64, JoinHandle<()>>>>,
    /// What each watched conversation holds for its page.
    transcripts: Arc<transcript::Transcripts>,
    /// Whom each watched conversation is, for what its page asks of its machine.
    watched: conversation_files::Watched,
    /// What reads each conversation shown from its timeline (`replica`).
    readers: replica::Readers,
    deliveries: watch_delivery::Deliveries,
    composer_inputs: composer_documents::Inputs,
    next: AtomicU64,
    page: AtomicU64,
    line_requests: line_reading::Requests,
    /// The file reads the page holds (`held_reads`).
    held_reads: held_reads::HeldReads,
}

impl Shell {
    fn new(connection: connection::Connection) -> Self {
        Self {
            connection,
            watches: Default::default(),
            transcripts: Default::default(),
            watched: Default::default(),
            readers: Default::default(),
            deliveries: Default::default(),
            composer_inputs: Default::default(),
            next: AtomicU64::new(0),
            page: AtomicU64::new(0),
            line_requests: Default::default(),
            held_reads: Default::default(),
        }
    }

    fn world(&self) -> World {
        self.connection.world()
    }

    fn close_page(&self) {
        self.page.fetch_add(1, Ordering::Relaxed);
        self.world().close_file_searches();
        self.world().close_line_sources();
        self.line_requests.cancel_all();
        self.held_reads.release_all();
        for (_, watch) in self.watches.lock().drain() {
            watch.abort();
        }
        self.transcripts.close_all();
        self.watched.clear();
        self.readers.clear();
        self.deliveries.close_all();
        self.composer_inputs.clear();
    }

    fn follow(
        &self,
        page: u64,
        id: u64,
        work: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), String> {
        let mut watches = self.watches.lock();
        if self.page.load(Ordering::Relaxed) != page {
            return Err("the conversation's page closed".into());
        }
        let registry = Arc::downgrade(&self.watches);
        let task = crate::port::async_runtime::spawn(async move {
            struct Finished {
                registry: std::sync::Weak<Mutex<HashMap<u64, JoinHandle<()>>>>,
                id: u64,
            }
            impl Drop for Finished {
                fn drop(&mut self) {
                    if let Some(registry) = self.registry.upgrade() {
                        registry.lock().remove(&self.id);
                    }
                }
            }
            let _finished = Finished { registry, id };
            work.await;
        });
        watches.insert(id, task);
        Ok(())
    }
}

#[derive(Serialize)]
struct Spoken {
    to: Address,
    landed: Landed,
    /// The words' id where they went, to know them among what that machine
    /// keeps (`Piece::Now`).
    delivery: Option<fastctx_types::NoticeId>,
}

/// Why words were not said: `again` when no answer came, so the page says
/// them again under the same id once it can.
#[derive(Serialize)]
pub(crate) struct NotSaid {
    pub(crate) message: String,
    pub(crate) again: bool,
}

fn resident(id: String) -> Result<ResidentId, String> {
    ResidentId::try_from(id).map_err(|error| error.to_string())
}

fn new_machine_name(name: Option<String>) -> Result<Option<fastctx_types::MachineName>, String> {
    name.map(|name| name.parse::<fastctx_types::MachineName>().map_err(|error| error.to_string())).transpose()
}

fn machine(name: Option<String>) -> Result<Option<fastctx_types::access::Written>, String> {
    name.map(|name| name.parse::<fastctx_types::access::Written>().map_err(|error| error.to_string())).transpose()
}
