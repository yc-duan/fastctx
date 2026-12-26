//! The login's machine consumes Sound's short-lived grants. Only verified
//! conversation attachment receipts travel to readers or survive a restart.

use crate::{
    Node, attachments,
    leases::{Lease, Registry},
};
use fastctx_hosts::codex::SoundFile;
use fastctx_types::{
    NoticeId, ResidentId,
    attachments::Attachment,
    session::{Happened, SessionChange, SessionEvent},
};
use std::{sync::Arc, time::Duration};
use tokio::sync::{Mutex, OwnedMutexGuard, Semaphore};

mod download;
mod fork;
mod wave;

pub(super) use fork::inherit;

fn result_id(thread: &str, turn: &str, item: &str) -> NoticeId {
    crate::speech::fixed_id("sound-result", &[thread, turn, item])
}

type Key = (ResidentId, NoticeId);
type Gate = Arc<Mutex<()>>;
pub(super) type Pending = Registry<Key, Gate>;
static SLOTS: Semaphore = Semaphore::const_new(2);

/// A call to read_media can follow the result in the very same Code Mode
/// script. Wait only for the named file, never for the rest of the turn.
pub(crate) async fn arriving(node: &Node, resident: &ResidentId, id: &NoticeId) -> bool {
    if let Some(gate) = node.unclaimed.sounds.get(&(resident.clone(), id.clone())) {
        return tokio::time::timeout(Duration::from_secs(25), gate.lock()).await.is_ok();
    }
    true
}

struct Transfer {
    file: SoundFile,
    gate: Lease<Key, Gate>,
    first: Option<OwnedMutexGuard<()>>,
}

impl Transfer {
    fn new(node: &Node, resident: &ResidentId, file: SoundFile) -> Self {
        let gate = node.unclaimed.sounds.get_or_insert_with(&(resident.clone(), file.id.clone()), Gate::default);
        let first = Arc::clone(&gate).try_lock_owned().ok();
        Self { file, gate, first }
    }

    async fn run(self, node: &Arc<Node>, resident: &ResidentId) -> Result<Attachment, String> {
        let Self { file, gate, first } = self;
        let _only = match first {
            Some(first) => first,
            None => Arc::clone(&gate).lock_owned().await,
        };
        let directory = node.world.conversation(resident);
        let wanted = file.id.clone();
        // The same task may be reopened under a new tool item and grant.
        let old =
            fastctx_platform::task::blocking(move || attachments::delivered::generated(&directory, &wanted)).await;
        if let Ok(Some(old)) = old
            && old.file.media_type == file.mime
            && file.size.is_none_or(|n| n == old.file.size)
        {
            let checking = node.clone();
            if let Some(found) = fastctx_platform::task::blocking(move || {
                attachments::verified_original(&checking, &old, &Default::default()).ok().map(|_| old)
            })
            .await
            {
                return Ok(found);
            }
        }
        let _slot = SLOTS.acquire().await.map_err(|_| "Sound download stopped".to_string())?;
        node.residents.active(resident).map_err(|error| error.message)?;
        let bytes = tokio::time::timeout(Duration::from_secs(150), download::take(&file))
            .await
            .map_err(|_| "Sound download timed out".to_string())??;
        let info = fastctx_types::attachments::UploadFile {
            name: file.name,
            media_type: file.mime.into(),
            size: bytes.size,
            sha256: bytes.sha256,
        };
        attachments::generated::keep(node, resident, file.id, info, bytes.file).await.map_err(|error| error.message)
    }
}

pub(super) fn receive(
    node: &Arc<Node>,
    root: &str,
    thread: String,
    turn: String,
    item: String,
    at: jiff::Timestamp,
    files: Vec<SoundFile>,
) {
    let Some(resident) = node.residents.resident_of_thread(root) else { return };
    if node.residents.active(&resident).is_err() {
        return;
    }
    let id = result_id(&thread, &turn, &item);
    let turn = (thread == root).then_some(turn);
    let work: Vec<_> = files.into_iter().map(|file| Transfer::new(node, &resident, file)).collect();
    let (node, root) = (node.clone(), root.to_string());
    fastctx_platform::task::spawn(async move {
        let mut files = Vec::new();
        let mut missing = Vec::new();
        let results = futures_util::future::join_all(work.into_iter().map(|transfer| {
            let name = transfer.file.name.clone();
            let running = fastctx_platform::task::guarded(transfer.run(&node, &resident));
            async move {
                let result = running.await.unwrap_or_else(|_| Err("Sound transfer interrupted".to_owned()));
                (name, result)
            }
        }))
        .await;
        for (name, result) in results {
            match result {
                Ok(receipt) => files.push(receipt),
                Err(why) => {
                    node.log.line(format_args!("saving a Sound result for {resident}: {why}"));
                    missing.push(name);
                }
            }
        }
        let _place = node.places.using(resident.as_str()).await;
        if node.residents.resident_of_thread(&root).as_ref() != Some(&resident)
            || node.residents.active(&resident).is_err()
        {
            return;
        }
        let (files, waves) = fastctx_platform::task::blocking(move || {
            let waves: std::collections::BTreeMap<_, _> = files
                .iter()
                .filter(|file| file.file.media_type == "audio/wav")
                .filter_map(|file| wave::preview(file).map(|wave| (file.id.clone(), wave)))
                .collect();
            (files, waves)
        })
        .await;
        let event = SessionEvent {
            at,
            happened: Happened::Changed {
                turn,
                change: SessionChange::Metadata {
                    metadata: fastctx_types::session::generated::Sound { id: id.clone(), item, files, missing, waves }
                        .metadata(),
                },
            },
        };
        let directory = node.world.conversation(&resident);
        let keep = event.clone();
        let result =
            crate::delivery::local(&directory, move |directory| crate::delivery::event(directory, id.as_str(), &keep))
                .await;
        match result {
            Ok(true) => {
                node.watchers.publish(&resident, &event);
                node.watchers.changed.tell(&resident);
                crate::timeline::runs_changed(&node, &resident);
            }
            Ok(false) => {}
            Err(error) => node.log.line(format_args!("recording a Sound result for {resident}: {error}")),
        }
    });
}
