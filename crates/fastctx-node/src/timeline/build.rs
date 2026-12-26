//! Making a conversation's timeline from its history as it is read whole:
//! the history is compared with the timeline by identity, and only what
//! changed is written. Reading the whole history costs what the history is
//! long; it is done here, after the fact and for all viewers at once, where
//! every viewer's opening once did it.

use super::identity::{self, Identity};
use super::order;
use crate::Node;
use fastctx_content::{Batch, Checkpoint, Content, RECORD_BYTES, Record, State, StreamKey};
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::session::SessionEvent;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A body that is the event itself, as JSON after this byte.
pub(super) const EVENT: u8 = b'E';
/// A body that stands for an event kept whole as an object: after this byte,
/// its length and what is shown in its place.
pub(super) const OVERSIZED: u8 = b'O';

/// The records one batch brings to the timeline, at most.
const BATCH_RECORDS: usize = 2_048;
const BATCH_BYTES: usize = 4 * 1024 * 1024;

/// What a build came to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Built {
    /// The events of the history read.
    pub events: usize,
    /// Those written, as new or in another place.
    pub written: usize,
    /// The items the history no longer holds.
    pub gone: usize,
    /// The reading missed a record: built again once it can be read whole.
    pub unread: bool,
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

/// Reads the conversation's history, without keeping its host awake for the
/// reading, and brings its timeline to it. A history whose version it was
/// last built from is not read at all. The timeline in the asset library is
/// brought apart (`super::tail`).
/// The content timeline's builds, one per conversation at a time.
static BUILDS: super::serial::Serial = super::serial::Serial::new();

pub(crate) async fn build(node: &Arc<Node>, resident: &ResidentId) -> Result<Built, Failure> {
    let building = BUILDS.hold(resident).await;
    let content = node.content()?.clone();
    let name = super::checkpoint(resident.as_str());
    // Taken before the history is read: what is read is at least as new.
    let version = crate::held_history::stamp(node, resident).await?.map(String::into_bytes);
    let current = match &version {
        Some(version) => {
            let (reading, name, held) = (content.clone(), name.clone(), building.clone());
            let built = fastctx_platform::task::blocking(move || {
                let _held = held;
                reading.checkpoint(&name)
            })
            .await
            .map_err(failure)?;
            built.as_ref() == Some(version)
        }
        None => false,
    };
    if current {
        return Ok(Built { events: 0, written: 0, gone: 0, unread: false });
    }
    let history = super::source::read(node, resident).await?;
    let unread = history.unread;
    let stream = super::stream(resident);
    // A reading that missed a record is not the version's history.
    let checkpoint = (!unread).then(|| Checkpoint { name, state: version.clone().unwrap_or_default() });
    let held = building.clone();
    let mut built = fastctx_platform::task::blocking(move || {
        let _held = held;
        write(&content, &stream, history, unread, checkpoint)
    })
    .await?;
    built.unread = unread;
    Ok(built)
}

fn write(
    content: &Content,
    stream: &StreamKey,
    mut history: super::source::History,
    unread: bool,
    checkpoint: Option<Checkpoint>,
) -> Result<Built, Failure> {
    let had: HashMap<Identity, u64> = content
        .places(stream)
        .map_err(failure)?
        .into_iter()
        .filter_map(|place| {
            let identity = place.item.as_slice().try_into().ok()?;
            Some((identity, u64::from_be_bytes(place.order.as_slice().try_into().ok()?)))
        })
        .collect();
    // A reading that missed some record is not the history as its files hold
    // it: what the timeline holds of it stays, until one reads it whole.
    if unread && !had.is_empty() {
        return Ok(Built { events: history.ids.len(), written: 0, gone: 0, unread: false });
    }
    let kept: Vec<Option<u64>> = history.ids.iter().map(|identity| had.get(identity).copied()).collect();
    let keys = order::assign(&kept);
    let now: HashSet<&Identity> = history.ids.iter().collect();

    let mut pending = Pending { content, stream, records: Vec::new(), bytes: 0 };
    let mut gone = 0;
    for (identity, key) in &had {
        if !now.contains(identity) {
            pending.push(Record { item: identity.to_vec(), order: key.to_be_bytes().to_vec(), state: State::Gone })?;
            gone += 1;
        }
    }
    drop(now);
    let mut written = 0;
    let mut index = 0;
    while index < keys.len() {
        for row in history.next_encoded()? {
            let slot = index;
            index += 1;
            if kept[slot] == Some(keys[slot]) {
                continue;
            }
            let state = state(content, row.record)?;
            pending.push(Record { item: row.identity, order: keys[slot].to_be_bytes().to_vec(), state })?;
            written += 1;
        }
    }
    pending.flush(checkpoint)?;
    Ok(Built { events: history.ids.len(), written, gone, unread: false })
}

/// An event as its record holds it: itself, or when it is too large for a
/// record, an object and what is shown in its place.
fn state(content: &Content, encoded: Vec<u8>) -> Result<State, Failure> {
    if encoded.len() < RECORD_BYTES {
        let mut body = Vec::with_capacity(encoded.len() + 1);
        body.push(EVENT);
        body.extend_from_slice(&encoded);
        return Ok(State::Is { body, objects: Vec::new() });
    }
    let event: SessionEvent = serde_json::from_slice(&encoded).map_err(failure)?;
    let object = content.objects().put(&encoded).map_err(failure)?;
    let mut body = vec![OVERSIZED];
    body.extend_from_slice(
        &serde_json::to_vec(&serde_json::json!({
            "bytes": encoded.len(),
            "slim": super::preview::preview(&event),
            "text_bytes": fastctx_client::timeline_usage::text_bytes(&event),
            "likeness": identity::likeness(&event, &encoded)
        }))
        .map_err(failure)?,
    );
    Ok(State::Is { body, objects: vec![object] })
}

/// Records on their way to the timeline, a bounded batch at a time. The
/// timeline is made again from its sources, so no batch waits for the disk.
struct Pending<'a> {
    content: &'a Content,
    stream: &'a StreamKey,
    records: Vec<Record>,
    bytes: usize,
}

impl Pending<'_> {
    fn push(&mut self, record: Record) -> Result<(), Failure> {
        self.bytes += 128
            + match &record.state {
                State::Is { body, .. } => body.len(),
                State::Gone => 0,
            };
        self.records.push(record);
        if self.records.len() >= BATCH_RECORDS || self.bytes >= BATCH_BYTES {
            self.flush(None)?;
        }
        Ok(())
    }

    /// Appends what is pending; with a checkpoint, as the build's last
    /// batch, which keeps the version the timeline now holds.
    fn flush(&mut self, checkpoint: Option<Checkpoint>) -> Result<(), Failure> {
        if self.records.is_empty() && checkpoint.is_none() {
            return Ok(());
        }
        let records = std::mem::take(&mut self.records);
        self.bytes = 0;
        self.content
            .append(Batch { stream: self.stream.clone(), generation: 0, records, checkpoint, durable: false })
            .map_err(failure)?;
        Ok(())
    }
}
