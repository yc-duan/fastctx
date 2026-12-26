//! Read only newly authored text on the machine that owns the conversation.
//! The marker always denotes a fully consumed item. A continuation inside
//! a large message resumes before that item, at its next UTF-8 boundary.

pub(super) mod receipt;

use super::{Node, evidence};
use crate::timeline::reads::{self, Anchor, Place};
use fastctx_client::timeline_copy::{Shown, decode_place, encode_place};
use fastctx_platform::readings::counter;
use fastctx_types::{
    Address, ResidentId,
    ipc::Failure,
    memories::{
        Evidence, Origin,
        source::{Batch, Cursor, Passage, Target},
    },
    session::{Happened, SessionEvent, Speaker, What},
    timeline_pages::OBJECT_BYTES,
};
use jiff::Timestamp;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const BYTE_BUDGET: usize = 42 * 1024;
const ITEMS: usize = 96;
const PAGE: u32 = 256;
const SCAN_PAGES: usize = 32;

#[derive(Deserialize)]
struct Header {
    at: Timestamp,
}

#[derive(Deserialize)]
struct Row<'a> {
    #[serde(borrow)]
    event: &'a str,
}
#[derive(Deserialize)]
struct Finished<'a> {
    #[serde(borrow)]
    item: Kind<'a>,
}
#[derive(Deserialize)]
struct Kind<'a> {
    #[serde(borrow)]
    kind: &'a str,
}

pub(super) fn wanted(bytes: &[u8]) -> bool {
    match serde_json::from_slice::<Row<'_>>(bytes) {
        Ok(Row { event: "heard" | "turn_ended" }) => true,
        Ok(Row { event: "finished" }) => {
            serde_json::from_slice::<Finished<'_>>(bytes).is_ok_and(|v| v.item.kind == "message")
        }
        _ => false,
    }
}

pub(super) fn authored(node: &Node, id: &ResidentId, shown: Shown) -> Result<Option<SessionEvent>, Failure> {
    let bytes = match shown {
        Shown::Event(bytes) => {
            if !wanted(&bytes) {
                return Ok(None);
            }
            bytes
        }
        Shown::Oversized { bytes, slim, object } => {
            let Some(preview) = slim else { return Ok(None) };
            if !wanted(&preview) {
                return Ok(None);
            }
            if bytes > 64 * 1024 * 1024 {
                return Err(Failure::new("a source message is too large to read safely"));
            }
            let mut body = Vec::with_capacity(bytes as usize);
            while body.len() < bytes as usize {
                let offset = body.len() as u64;
                let block =
                    reads::object(node, id, &object.hash, offset, (bytes - offset).min(OBJECT_BYTES as u64) as u32)?
                        .filter(|part| !part.is_empty())
                        .ok_or_else(|| Failure::new("a source message is not available yet"))?;
                body.extend_from_slice(&block);
            }
            counter("memories.source.object_bytes").add(body.len() as u64);
            body
        }
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|_| Failure::new("a source message could not be read"))
}

fn beginning() -> Anchor {
    Anchor::After(Place { order: Vec::new(), item: Vec::new() })
}

/// On first use on an existing conversation, locate the lower bound from
/// the tail. Older skipped material is still excluded by the input time.
fn start(node: &Node, target: &Target, cursor: &Cursor, since: Timestamp) -> Result<Anchor, Failure> {
    if let Some(place) = cursor.after.clone() {
        return reads::relocated(node, &target.resident, decode_place(place)?).map(Anchor::After);
    }
    if target.entered >= since {
        return Ok(beginning());
    }
    let mut where_from = Anchor::Latest;
    for _ in 0..SCAN_PAGES {
        let page = reads::page(node, &target.resident, &where_from, PAGE, 1024 * 1024)?;
        let Some(older) = page.older else { return Ok(beginning()) };
        if page
            .entries
            .iter()
            .find_map(|e| {
                let bytes = match &e.shown {
                    Shown::Event(b) => b,
                    Shown::Oversized { slim, .. } => slim.as_ref()?,
                };
                serde_json::from_slice::<Header>(bytes).ok().map(|r| r.at)
            })
            .is_some_and(|at| at < since)
        {
            where_from = Anchor::Before(older);
            let prior = reads::page(node, &target.resident, &where_from, 1, 1024 * 1024)?;
            return Ok(prior.entries.into_iter().next().map_or_else(beginning, |entry| Anchor::After(entry.place)));
        }
        where_from = Anchor::Before(older);
    }
    Ok(beginning())
}

struct Window<'a> {
    target: &'a Target,
    since: Timestamp,
    address: Address,
    blocked: BTreeSet<String>,
    batch: Batch,
    remaining: usize,
}

impl<'a> Window<'a> {
    fn new(node: &Node, target: &'a Target, cursor: Cursor, since: Timestamp) -> Self {
        Self {
            target,
            since,
            address: Address { machine: node.machine(), resident: target.resident.clone() },
            blocked: BTreeSet::new(),
            remaining: BYTE_BUDGET,
            batch: Batch {
                passages: Vec::new(),
                input_found: target.position.input.is_none() || cursor.input == target.position.input,
                end_found: target.position.ended.is_none() || cursor.ended == target.position.ended,
                cursor,
                more: false,
            },
        }
    }

    fn add(&mut self, event: SessionEvent, place: Place) -> bool {
        let cursor = &mut self.batch.cursor;
        let (turn, speaker, text) = match event.happened {
            Happened::Heard { delivery, from: Some(from), turn: Some(turn), text, notice: None, .. } => {
                if event.at < self.since {
                    return true;
                }
                // A receipt can reach the reader before this timeline row.
                // It still anchors subsequent messages, but its text has
                // already been consumed. Never skip a split message.
                if delivery.is_some()
                    && cursor.input == delivery
                    && cursor.offset == 0
                    && cursor.turn.as_deref() == Some(turn.as_str())
                {
                    return true;
                }
                if cursor.turn.as_deref() != Some(turn.as_str()) {
                    cursor.turn = Some(turn.clone());
                    cursor.excluded = false;
                    cursor.last_text = None;
                }
                if delivery.is_some() {
                    cursor.input = delivery
                }
                if cursor.input == self.target.position.input {
                    self.batch.input_found = true;
                }
                if evidence::private(&text) || evidence::opted_out(&text) {
                    cursor.excluded = true;
                    self.blocked.insert(turn);
                    return true;
                }
                (turn, Some(from), text)
            }
            Happened::Finished { turn, item } if matches!(item.what, What::Message { .. }) => {
                let What::Message { text } = item.what else { unreachable!() };
                (turn, None, text)
            }
            Happened::TurnEnded { turn, end } => {
                cursor.ended = Some(turn.clone());
                if cursor.ended == self.target.position.ended {
                    self.batch.end_found = true;
                }
                let Some(text) = end.last_message else { return true };
                let digest = format!("{:x}", Sha256::digest(text.trim().as_bytes()));
                if cursor.last_text.as_ref() == Some(&digest) && cursor.offset == 0 {
                    return true;
                }
                (turn, None, text)
            }
            _ => return true,
        };
        if cursor.turn.as_deref() != Some(turn.as_str())
            || cursor.excluded
            || text.trim().is_empty()
            || evidence::private(&text)
        {
            cursor.offset = 0;
            return true;
        }
        if speaker.is_none() {
            cursor.last_text = Some(format!("{:x}", Sha256::digest(text.trim().as_bytes())));
        }
        let start = if text.is_char_boundary(cursor.offset) { cursor.offset } else { 0 };
        let mut end = (start + self.remaining).min(text.len());
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        if end > start {
            self.batch.passages.push(Passage {
                requester: matches!(speaker, Some(Speaker::Resident { .. })),
                evidence: Evidence {
                    place: Some(encode_place(place)),
                    address: Some(self.address.clone()),
                    origin: Origin::Conversation,
                    turn: Some(turn),
                    at: event.at,
                    user: matches!(speaker, Some(Speaker::User { .. })),
                    quote: String::new(),
                },
                text: text[start..end].to_string(),
            });
            self.remaining -= end - start;
        }
        cursor.offset = if end < text.len() { end } else { 0 };
        end == text.len()
    }

    fn finish(mut self, more: bool) -> Batch {
        self.batch.passages.retain(|p| p.evidence.turn.as_ref().is_none_or(|turn| !self.blocked.contains(turn)));
        self.batch.more = more;
        counter("memories.source.text_bytes").add(self.batch.passages.iter().map(|p| p.text.len() as u64).sum());
        self.batch
    }
}

pub(super) fn read(node: &Node, target: &Target, cursor: Cursor, since: Timestamp) -> Result<Batch, Failure> {
    counter("memories.source.batches").add(1);
    let (about, _) = node.residents.about(&target.resident).ok_or_else(|| Failure::not_run("the source is gone"))?;
    let mut anchor = start(node, target, &cursor, since)?;
    let mut window = Window::new(node, target, cursor, since);
    for _ in 0..SCAN_PAGES {
        let page = reads::page(node, &target.resident, &anchor, PAGE, 1024 * 1024)?;
        counter("memories.source.rows").add(page.entries.len() as u64);
        for entry in page.entries {
            if window.remaining < 4 || window.batch.passages.len() >= ITEMS {
                return Ok(window.finish(true));
            }
            // Host diagnostics can trail a user message in the partial
            // history and move past the next turn when it is committed.
            // Only the conversation itself is a reliable resume point.
            if let Some(event) = authored(node, &target.resident, entry.shown)? {
                if let Happened::Heard { from, notice, turn, .. } = &event.happened
                    && (notice.is_some()
                        || turn.is_none()
                        || from.as_ref().is_none_or(|s| !super::authored_input(node, &about.origin, s)))
                {
                    continue;
                }
                if !window.add(event, entry.place.clone()) {
                    return Ok(window.finish(true));
                }
                window.batch.cursor.after = Some(encode_place(entry.place));
            }
        }
        let Some(next) = page.newer else { return Ok(window.finish(false)) };
        // A long stretch of tools still needs bounded forward progress.
        window.batch.cursor.after = Some(encode_place(next.clone()));
        anchor = Anchor::After(next);
    }
    Ok(window.finish(true))
}
