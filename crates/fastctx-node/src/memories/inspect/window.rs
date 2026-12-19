//! Read a bounded neighborhood in the original turn. Never send tool
//! calls, private text, later turns or a replacement for a missing quote.

use super::{Evidence, Failure, Node, ResidentId, absent};
use crate::{
    memories::{batch, evidence},
    timeline::reads::{self, Anchor, Place},
};
use fastctx_client::timeline_copy::{Shown, decode_place};
use fastctx_types::session::{Happened, Speaker, What};
use jiff::Timestamp;
use std::fmt::Write;

fn clipped(text: &str, at: usize, length: usize, room: usize) -> String {
    let start = text.ceil_char_boundary(at.saturating_sub(room.saturating_sub(length) / 2));
    let end = text.floor_char_boundary(text.len().min(start + room));
    format!("{}{}{}", if start == 0 { "" } else { "…" }, &text[start..end], if end == text.len() { "" } else { "…" })
}

pub(super) fn near(node: &Node, id: &ResidentId, proof: Evidence, since: Timestamp) -> Result<String, Failure> {
    let place = reads::relocated(node, id, decode_place(proof.place.clone().ok_or_else(absent)?)?)?;
    if place.order.is_empty() {
        return Err(absent());
    }
    let turn = proof.turn.as_deref().ok_or_else(absent)?;
    let before = reads::page(node, id, &Anchor::Before(place.clone()), 96, 512 * 1024)?;
    let begin = Place { order: place.order.clone(), item: Vec::new() };
    let forward = reads::page(node, id, &Anchor::After(begin), 96, 512 * 1024)?;
    if before.revision != forward.revision {
        return Err(absent());
    }
    let mut lines = Vec::new();
    let mut matched = None;
    // Large timeline rows can be small references to multi-megabyte
    // objects. If the neighbors cannot be checked together, only read
    // the exact message already named and authorized by the citation.
    let adjacent = before
        .entries
        .iter()
        .chain(&forward.entries)
        .filter(|row| row.place.item != place.item)
        .map(|row| match &row.shown {
            Shown::Oversized { bytes, slim: Some(slim), .. } if batch::wanted(slim) => *bytes,
            _ => 0,
        })
        .fold(0u64, u64::saturating_add);
    let isolated = adjacent > 2 * 1024 * 1024;
    for row in before.entries.into_iter().filter(|r| r.place.order < place.order).chain(forward.entries) {
        let same = row.place.item == place.item;
        if isolated && !same {
            continue;
        }
        let Some(event) = batch::authored(node, id, row.shown)? else { continue };
        if event.at < since {
            continue;
        }
        let (user, text) = match event.happened {
            Happened::Heard { from: Some(Speaker::User { .. }), turn: Some(t), text, notice: None, .. }
                if t == turn =>
            {
                (true, text)
            }
            Happened::Finished { turn: t, item } if t == turn => {
                let What::Message { text } = item.what else { continue };
                (false, text)
            }
            Happened::TurnEnded { turn: t, end } if t == turn => {
                let Some(text) = end.last_message else { continue };
                if !same
                    && lines
                        .last()
                        .is_some_and(|(_, _, previous): &(Timestamp, bool, String)| previous.trim() == text.trim())
                {
                    continue;
                }
                (false, text)
            }
            _ => continue,
        };
        let private = evidence::private(&text);
        if user && (private || evidence::opted_out(&text)) {
            return Err(absent());
        }
        if private || text.trim().is_empty() {
            continue;
        }
        let (at, len, room) = if same {
            if proof.user != user || event.at != proof.at {
                return Err(absent());
            }
            matched = Some(lines.len());
            (text.find(&proof.quote).ok_or_else(absent)?, proof.quote.len(), 2700)
        } else {
            (0, 0, 850)
        };
        lines.push((event.at, user, clipped(&text, at, len, room)));
    }
    let pos = matched.ok_or_else(absent)?;
    let mut out = format!("{} · original turn (historical evidence only; * marks the cited message)\n", proof.source());
    if isolated {
        out.push_str("Nearby messages omitted because of their size.\n");
    }
    for (i, (at, user, text)) in lines.iter().enumerate().skip(pos.saturating_sub(2)).take_while(|(i, _)| *i <= pos + 2)
    {
        let _ = writeln!(
            out,
            "{} {at} {} {text:?}",
            if i == pos { "*" } else { "-" },
            if *user { "user" } else { "assistant" }
        );
    }
    Ok(out)
}
