//! Local evidence for pictures from jobs executed on this computer.
//! A timeline copy usually has the summary, not the large event object.
//! The summary points at the exact capture, never the current working file.

use super::{File, job_picture::Request};
use crate::{Node, timeline};
use fastctx_client::{
    cache::{Cache, LastPageKey},
    timeline_copy::{self, Copy, Shown},
};
use fastctx_content::v2::{Kind as _, Timeline};
use fastctx_platform::{sync::Mutex, task};
use fastctx_types::{
    Address, ResidentId,
    access::Written,
    attachments::ToolImage,
    timeline_pages::{TimelineChange, TimelineEvent, TimelineShown, TimelineTold},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) fn indexed(copy: &Copy, owner: &Address, wanted: &ToolImage, hash: &[u8; 32]) -> Option<Request> {
    let key = timeline::names::named_base(&format!("item/{}", wanted.item));
    let row = copy.library().item(copy.scope(), Timeline::STREAM, &key).ok()??;
    let Shown::Oversized { slim: Some(slim), object, .. } = timeline_copy::shown(&row.body, &row.objects).ok()? else {
        return None;
    };
    if &object.hash != hash {
        return None;
    }
    Request::of(owner, wanted, &slim)
}

/// The displayed timeline can advance between last-page saves. Keep only
/// a small number of verified frame selectors from those updates. This is
/// not a grant: each use checks the live reader before and after the read.
struct Seen {
    reader: LastPageKey,
    generation: u64,
    object: String,
    frame: Arc<Request>,
}

static SEEN: LazyLock<Mutex<VecDeque<Seen>>> = LazyLock::new(Default::default);

pub(crate) async fn note(node: &Arc<Node>, machine: &Written, resident: &ResidentId, views: u64, page: &TimelineTold) {
    if node.is_here(machine) || views != *node.views.borrow() {
        return;
    }
    let mut frames = Vec::new();
    let mut take = |entry: &TimelineEvent| {
        let TimelineShown::Oversized { object, slim: Some(slim), .. } = &entry.shown else { return };
        if frames.len() >= 64 || object.len() != 64 || slim["event"] != "finished" || slim["item"]["name"] != "run" {
            return;
        }
        let Some(place) = slim["item"]["run"]["machine"].as_str().and_then(|s| s.parse().ok()) else { return };
        if !node.is_me(&place)
            || !slim["item"]["run"]["spans"]
                .as_array()
                .is_some_and(|spans| spans.iter().any(|span| span["piece"]["kind"] == "image"))
        {
            return;
        }
        let owner = Address { machine: machine.name.clone(), resident: resident.clone() };
        for frame in Request::local_frames(&owner, slim) {
            frames.push((object.clone(), frame));
        }
    };
    match page {
        TimelineTold::Page { events, revision: Some(revision), .. } if revision & timeline_copy::ELSEWHERE != 0 => {
            events.iter().for_each(take);
        }
        TimelineTold::Changes { changes, through, .. } if through & timeline_copy::ELSEWHERE != 0 => {
            for change in changes {
                if let TimelineChange::Is { event } = change {
                    take(event);
                }
            }
        }
        _ => return,
    }
    if frames.is_empty() {
        return;
    }
    let (node, machine, resident) = (node.clone(), machine.clone(), resident.clone());
    task::blocking(move || {
        let Some(reader) = timeline::last_page::identity(&node, &machine, &resident) else { return };
        let Ok(generation) = Cache::under(&node.root).and_then(|cache| cache.last_page_generation()) else { return };
        if views != *node.views.borrow() {
            return;
        }
        let mut seen = SEEN.lock();
        for (object, frame) in frames {
            if seen.len() >= 64 {
                seen.pop_front();
            }
            seen.push_back(Seen { reader: reader.clone(), generation, object, frame: Arc::new(frame) });
        }
    })
    .await;
}

fn recent(access: &LastPageKey, generation: u64, wanted: &ToolImage) -> Option<Arc<Request>> {
    SEEN.lock()
        .iter()
        .rev()
        .find(|seen| {
            seen.generation == generation
                && Some(&seen.object) == wanted.record.as_ref()
                && seen.reader == *access
                && seen.frame.identifies(wanted)
        })
        .map(|seen| seen.frame.clone())
}

fn saved(cache: &Cache, access: &LastPageKey, wanted: &ToolImage) -> Option<Arc<Request>> {
    let TimelineTold::Page { events, .. } = cache.last_page(access).ok()?? else { return None };
    events.iter().find_map(|entry| {
        let TimelineShown::Oversized { object, slim: Some(slim), .. } = &entry.shown else { return None };
        if Some(object) != wanted.record.as_ref() {
            return None;
        }
        Request::of(&access.address, wanted, &serde_json::to_vec(slim).ok()?).map(Arc::new)
    })
}

pub(super) fn last_page(node: &Node, owner: &Address, wanted: &ToolImage, cancel: &AtomicBool) -> Option<File> {
    let machine = owner.machine.clone().into();
    let current = || timeline::last_page::identity(node, &machine, &owner.resident);
    let access = current()?;
    let cache = Cache::under(&node.root).ok()?;
    let generation = cache.last_page_generation().ok()?;
    let request = recent(&access, generation, wanted).or_else(|| saved(&cache, &access, wanted))?;
    let file = request.on_executor(node, cancel)?;
    (current()? == access && cache.last_page_generation().ok()? == generation && !cancel.load(Ordering::Relaxed))
        .then_some(file)
}
