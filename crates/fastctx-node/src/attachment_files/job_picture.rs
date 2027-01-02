//! Recover a selected image from the command capture if the host reduced
//! the whole MCP reply to a clipped text block. Never read the working file.

use super::{File, decoded, failed};
use crate::Node;
use fastctx_hands::run::{allowance::Allowance, record, window};
use fastctx_platform::{disk, sync::Mutex, task};
use fastctx_types::{
    Address, JobId, MachineName,
    attachments::ToolImage,
    ipc::Failure,
    run::{OutputPiece, RunReply, RunState},
    run_facts::{DisplayPiece, RunFacts},
    session::Fingerprint,
};
use serde::Deserialize as _;
use sha2::{Digest as _, Sha256};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// A remote capture can still be arriving when the tool first appears.
/// Only use a warm block after verifying the exact event and its digest.
const HOT: usize = 12 << 20;
const REPLAY: u64 = 64 << 20;

struct Block {
    owner: Address,
    job: JobId,
    call: String,
    turn: String,
    digest: String,
    data: Arc<str>,
}
static RECENT: LazyLock<Mutex<VecDeque<Block>>> = LazyLock::new(Default::default);

pub(crate) fn remember(owner: &Address, call: Option<&str>, reply: &RunReply) {
    let (Some(run), Some(call)) = (&reply.run, call) else { return };
    let Some(turn) = run.turn.as_deref() else { return };
    let mut spans = run.spans.iter().filter_map(|span| match &span.piece {
        DisplayPiece::Image { encoded_sha256, .. } => Some(encoded_sha256.as_ref()),
        _ => None,
    });
    for piece in &reply.output.pieces {
        let OutputPiece::Image { base64, .. } = piece else { continue };
        let Some(Some(digest)) = spans.next() else { continue };
        retain(owner, &reply.job, call, turn, digest, base64);
    }
}

fn retain(owner: &Address, job: &JobId, call: &str, turn: &str, digest: &str, base64: &str) {
    if base64.is_empty() || base64.len() > HOT {
        return;
    }
    let block = Block {
        owner: owner.clone(),
        job: job.clone(),
        call: call.to_owned(),
        turn: turn.to_owned(),
        digest: digest.to_owned(),
        data: Arc::from(base64),
    };
    let mut cache = RECENT.lock();
    if cache
        .iter()
        .any(|b| b.owner == *owner && b.job == *job && b.call == call && b.turn == turn && b.digest == digest)
    {
        return;
    }
    let mut size = base64.len() + cache.iter().map(|b| b.data.len()).sum::<usize>();
    while size > HOT || cache.len() >= 32 {
        let Some(old) = cache.pop_front() else { break };
        size -= old.data.len();
    }
    cache.push_back(block);
}

pub(super) struct Request {
    owner: Address,
    job: JobId,
    machine: MachineName,
    turn: String,
    call: String,
    image: u32,
    count: usize,
    digest: Option<String>,
    capture: Option<Fingerprint>,
    mime: String,
    width: u32,
    height: u32,
}

#[derive(serde::Deserialize)]
struct Event {
    item: Item,
    event: String,
    turn: String,
}
#[derive(serde::Deserialize)]
struct Item {
    id: String,
    kind: String,
    name: String,
    server: String,
    run: RunFacts,
}

impl Request {
    pub(super) fn of(owner: &Address, wanted: &ToolImage, bytes: &[u8]) -> Option<Self> {
        let event: Event = serde_json::from_slice(bytes).ok()?;
        Self::frame(owner, wanted, &event)
    }

    /// Retain just the identities and image fingerprints in a displayed
    /// page, not the script, its paths, the input or the rest of the output.
    pub(super) fn local_frames(owner: &Address, slim: &serde_json::Value) -> Vec<Self> {
        let Ok(event) = Event::deserialize(slim) else { return Vec::new() };
        if event.item.id.len() > 1024 || event.turn.len() > 1024 {
            return Vec::new();
        }
        let mut wanted =
            ToolImage { turn: Some(event.turn.clone()), item: event.item.id.clone(), image: 0, record: None };
        let mut requests = Vec::new();
        while wanted.image < 16 {
            let Some(request) = Self::frame(owner, &wanted, &event) else { break };
            if request.digest.as_ref().is_none_or(|hash| hash.len() != 64) || request.mime.len() > 128 {
                break;
            }
            requests.push(request);
            wanted.image += 1;
        }
        requests
    }

    pub(super) fn identifies(&self, wanted: &ToolImage) -> bool {
        self.call == wanted.item && Some(&self.turn) == wanted.turn.as_ref() && self.image == wanted.image
    }

    fn frame(owner: &Address, wanted: &ToolImage, event: &Event) -> Option<Self> {
        if event.event != "finished"
            || event.item.kind != "tool"
            || event.item.id != wanted.item
            || Some(&event.turn) != wanted.turn.as_ref()
            || event.item.name != "run"
            || !(event.item.server == "fastctx" || event.item.server.ends_with("_fastctx"))
        {
            return None;
        }
        let run = &event.item.run;
        let turn = wanted.turn.as_ref()?;
        if run.turn.as_ref().is_some_and(|stored| stored != turn) {
            return None;
        }
        let mut count = 0;
        let mut chosen = None;
        for span in &run.spans {
            if let DisplayPiece::Image { image, mime, width, height, encoded_sha256 } = &span.piece {
                if *image as usize != count {
                    return None;
                }
                count += 1;
                if *image == wanted.image {
                    chosen = Some((mime, width, height, encoded_sha256))
                }
            }
        }
        let (mime, width, height, digest) = chosen?;
        // A changing prefix cannot identify what an older adapter showed.
        if digest.is_none()
            && (!matches!(run.state, RunState::Ended { .. })
                || run.output.as_ref().is_some_and(|r| r.content.is_none() || r.cut))
        {
            return None;
        }
        Some(Self {
            owner: owner.clone(),
            job: run.job.clone()?,
            machine: run.machine.clone(),
            turn: turn.clone(),
            call: wanted.item.clone(),
            image: wanted.image,
            count,
            digest: digest.clone(),
            capture: run.output.as_ref().and_then(|o| o.content.clone()),
            mime: mime.clone(),
            width: *width,
            height: *height,
        })
    }

    pub(super) async fn read(self, node: Arc<Node>, cancel: Arc<AtomicBool>) -> Result<File, Failure> {
        let this = Arc::new(self);
        let local = (this.clone(), node.clone(), cancel.clone());
        let ready = task::blocking(move || local.0.local(&local.1, &local.2)).await;
        if let Some(result) = ready {
            return result;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::original_gone());
        }
        let copy = crate::lines::copied::capture(
            &node,
            &this.machine,
            &this.job,
            this.owner.resident.clone(),
            this.call.clone(),
            this.turn.clone(),
            REPLAY,
        )
        .await
        .ok_or_else(Failure::original_gone)?;
        task::blocking(move || this.extract(&node, copy.path(), &cancel)).await
    }

    pub(super) fn on_executor(&self, node: &Node, cancel: &AtomicBool) -> Option<File> {
        if !node.is_me(&self.machine) || self.digest.is_none() || crate::relocation::here(node, &self.owner) {
            return None;
        }
        self.local(node, cancel)?.ok()
    }

    fn local(&self, node: &Node, cancel: &AtomicBool) -> Option<Result<File, Failure>> {
        if let Some(expected) = &self.digest {
            let warm = RECENT
                .lock()
                .iter()
                .rev()
                .find(|b| {
                    b.owner == self.owner
                        && b.job == self.job
                        && b.call == self.call
                        && b.turn == self.turn
                        && b.digest == *expected
                })
                .map(|b| b.data.clone());
            if let Some(data) = warm
                && self.matches(&data)
            {
                return Some(decoded(&node.world.image_reading(), &self.mime, &data).map_err(failed));
            }
        }
        // Without a per-frame or whole-capture fingerprint, use only the
        // immutable archived output of an ended, uncut historical call.
        if !crate::relocation::executor(node, &self.owner, &self.machine)
            || (self.digest.is_none() && self.capture.is_none())
        {
            return None;
        }
        let room = if crate::relocation::here(node, &self.owner) {
            node.world.conversation(&self.owner.resident)
        } else {
            node.world.owner(&node.names(), &self.owner)
        };
        let path = room.job_record(&self.job);
        let _lease = crate::job_reader::hold(node, &path)?;
        let job = record::read(&path).ok()?;
        let owner = job.owner.resident()?;
        let output = room.job_output(&self.job);
        if owner.resident != self.owner.resident
            || !(owner.machine == self.owner.machine
                || (crate::relocation::here(node, owner) && crate::relocation::here(node, &self.owner)))
            || job.id != self.job
            || !crate::relocation::executor(node, owner, &job.machine)
            || (job.machine != self.machine && !(node.is_me(&job.machine) && node.is_me(&self.machine)))
            || job.call_id.as_deref() != Some(&self.call)
            || job.turn.as_deref() != Some(&self.turn)
            || !crate::relocation::output(node, owner, &job.id, &job.machine, Path::new(&job.output), &output)
            || job.output_ended_at.is_none()
        {
            return None;
        }
        self.extract(node, &output, cancel).ok().map(Ok)
    }

    fn matches(&self, data: &str) -> bool {
        self.digest.as_ref().is_some_and(|expected| *expected == format!("{:x}", Sha256::digest(data.as_bytes())))
    }

    fn extract(&self, node: &Node, path: &Path, cancel: &AtomicBool) -> Result<File, Failure> {
        let length = disk::metadata(path).map_err(failed)?.len();
        if length > REPLAY || cancel.load(Ordering::Relaxed) {
            return Err(Failure::original_gone());
        }
        if self.digest.is_none()
            && let Some(expected) = &self.capture
            && (expected.size != length
                || fastctx_hands::files::content_fingerprint(path).map_err(failed)? != *expected)
        {
            return Err(Failure::original_gone());
        }
        let mut window =
            window::window_through(path, length, Allowance::of_resident(&self.owner.resident)).map_err(failed)?;
        // Pre-batch captures, including those from older peers, must still
        // resolve to the original bytes rather than today's encoding.
        if self.digest.is_some()
            && self.owner.resident.agent().as_str().starts_with("codex")
            && fastctx_hands::run::batch::oversized(&window.pieces)
            && !window
                .pieces
                .iter()
                .any(|piece| matches!(piece, OutputPiece::Image {base64, ..} if self.matches(base64)))
        {
            fastctx_hands::run::batch::fit(&mut window.pieces);
        }
        let mut found = None;
        let mut count = 0;
        for piece in window.pieces {
            let OutputPiece::Image { mime, width, height, base64, .. } = piece else { continue };
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::original_gone());
            }
            let matching = if let Some(expected) = &self.digest {
                let digest = format!("{:x}", Sha256::digest(base64.as_bytes()));
                // One cold replay also serves later frames from this batch.
                retain(&self.owner, &self.job, &self.call, &self.turn, &digest, &base64);
                *expected == digest
            } else {
                count == self.image as usize
            };
            if (width, height) == (self.width, self.height) && mime == self.mime && matching {
                found = Some(base64)
            }
            count += 1;
        }
        // Older answers have only their ordinal. Never guess which image
        // survived another cut if the selected counts differ.
        if (self.digest.is_none() && self.count != count) || cancel.load(Ordering::Relaxed) {
            return Err(Failure::original_gone());
        }
        decoded(&node.world.image_reading(), &self.mime, &found.ok_or_else(Failure::original_gone)?).map_err(failed)
    }
}
