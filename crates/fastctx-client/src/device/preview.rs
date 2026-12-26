//! A display-only copy for remote reads. The device's normal replica is
//! authoritative whenever it can serve the page itself.

use super::Device;
use crate::cache::LastPageKey;
use fastctx_platform::task;
use fastctx_types::ResidentId;
use fastctx_types::access::Written;
use fastctx_types::timeline_pages::{
    PAGE_BYTES, PAGE_EVENTS, PHONE_TAIL_BYTES, PHONE_TAIL_EVENTS, TimelineAsk, TimelineFrom, TimelineTold,
};
use std::sync::Arc;

pub(super) struct Capture {
    machine: Written,
    key: LastPageKey,
    generation: u64,
}

impl Device {
    fn preview_key(&self, machine: &Written, resident: &ResidentId) -> Option<LastPageKey> {
        let replica = self.replica.get()?;
        let session = self.reaching(machine).ok()?;
        let link = &session.link;
        let view = link.view();
        if !link.view_current() {
            return None;
        }
        LastPageKey::for_reader(replica.library(), &view, &machine.name, resident, |scope| replica.revoked(scope))
    }

    pub(crate) async fn preview(self: &Arc<Self>, machine: Written, resident: ResidentId) -> Option<TimelineTold> {
        let device = self.clone();
        task::blocking(move || {
            if !matches!(device.conversation_copy(&resident, Some(&machine)).ok()?, super::copy_reads::Held::Not) {
                return None;
            }
            let key = device.preview_key(&machine, &resident)?;
            let page = device.cache.last_page(&key).ok()??;
            (device.preview_key(&machine, &resident).as_ref() == Some(&key)).then_some(page)
        })
        .await
    }

    pub(super) async fn capture(self: &Arc<Self>, machine: Option<&Written>, request: &TimelineAsk) -> Option<Capture> {
        let TimelineAsk::Page { resident, from: TimelineFrom::Latest, max_events, max_bytes } = request else {
            return None;
        };
        if !matches!((*max_events, *max_bytes), (PAGE_EVENTS, PAGE_BYTES) | (PHONE_TAIL_EVENTS, PHONE_TAIL_BYTES)) {
            return None;
        }
        let (device, machine, resident) = (self.clone(), machine?.clone(), resident.clone());
        task::blocking(move || {
            let generation = device.cache.last_page_generation().ok()?;
            let key = device.preview_key(&machine, &resident)?;
            Some(Capture { machine, key, generation })
        })
        .await
    }

    pub(super) fn discard_page(&self, capture: Capture) {
        let cache = self.cache.clone();
        task::spawn_blocking(move || {
            if let Err(error) = cache.discard_last_pages(&capture.key.address) {
                eprintln!("discarding a conversation preview: {error}");
            }
        });
    }

    pub(super) fn remember_page(self: &Arc<Self>, capture: Capture, page: TimelineTold) {
        let device = self.clone();
        task::spawn_blocking(move || {
            let Capture { machine, key, generation } = capture;
            if device.preview_key(&machine, &key.address.resident).as_ref() == Some(&key)
                && let Err(error) = device.cache.keep_last_page(&key, generation, page)
            {
                eprintln!("keeping a conversation preview: {error}");
            }
        });
    }
}
