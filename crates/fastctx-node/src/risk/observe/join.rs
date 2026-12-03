//! Joins the host's word that a turn ended in a refusal and the run of
//! records of the same refusal into one event: one of each, of the same
//! login and session, the run's first trace written while the turn ran, or,
//! where when the turn began is not known, within two minutes of its end.
//! Of several that could join, the earliest told joins first, whether held
//! or kept, so two refusals told each way in their own order join as they
//! happened, before a start and after it alike. A turn
//! told of again is of the event it was of. What was told one way is held a
//! while for the other, by when it was written; past that, and after a
//! start, the events kept of the session are looked in, as the caller read
//! them.

use super::events::Event;
use fastctx_types::logins::LoginId;
use std::collections::HashMap;

/// How far outside its turn a run's first trace may be written and be of
/// it: what each side says of its time is to the millisecond, taken apart.
const SLACK: jiff::SignedDuration = jiff::SignedDuration::from_secs(5);
/// Where when a turn began is not known: how far from its end a run's first
/// trace may be written and be of it.
const NEAR: jiff::SignedDuration = jiff::SignedDuration::from_secs(120);
/// How long what was told one way is held for the other, by when it was
/// written.
const HELD_FOR: jiff::SignedDuration = jiff::SignedDuration::from_secs(10 * 60);
/// The most held for one session.
const PER_SESSION: usize = 64;

/// What was told lately of one session, held to be joined by the other way.
pub(crate) type Joining = HashMap<(LoginId, String), Vec<Lately>>;

/// An event lately told one way.
#[derive(Clone)]
pub(crate) struct Lately {
    id: String,
    /// The host turn it is of: told by the host, or joined to one.
    turn: Option<String>,
    /// When that turn began, where known.
    began: Option<jiff::Timestamp>,
    /// Told by the host's word; else by its records.
    host: bool,
    /// When its turn ended, told by the host; when its first trace was
    /// written, told by its records.
    written: jiff::Timestamp,
    /// Joined by the other way already: none joins it again.
    joined: bool,
}

/// Whether a run whose first trace was written at `written` is of a turn
/// that began at `began`, where known, and ended at `ended`.
fn ran_in(began: Option<jiff::Timestamp>, ended: jiff::Timestamp, written: jiff::Timestamp) -> bool {
    match began {
        Some(began) => began - SLACK <= written && written <= ended + SLACK,
        None => ended.duration_since(written).abs() <= NEAR,
    }
}

fn tidy(list: &mut Vec<Lately>, now: jiff::Timestamp) {
    list.retain(|lately| now.duration_since(lately.written) <= HELD_FOR);
    if list.len() > PER_SESSION {
        list.sort_by_key(|lately| lately.written);
        let over = list.len() - PER_SESSION;
        list.drain(..over);
    }
}

/// How an event was found for what was told one way.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Found {
    /// Told the other way lately, and held.
    Held,
    /// Told the other way longer ago, or before the node started, and kept.
    Kept,
    /// Told no other way yet: a fresh event, held to be joined.
    Fresh,
}

/// The event a run of records of `session` of `login`, its first trace
/// written at `written`, is of: the earliest turn the host told of that it
/// was written in, joined by no run yet, held or among `kept`, the events
/// kept of the session as they stand; else `fresh`, held to be joined.
pub(super) fn file(
    joining: &mut Joining,
    login: &LoginId,
    session: &str,
    written: jiff::Timestamp,
    fresh: &str,
    kept: &[Event],
) -> (String, Found) {
    let list = joining.entry((login.clone(), session.to_string())).or_default();
    tidy(list, jiff::Timestamp::now());
    // The earliest of those held and those kept, so what is held a while
    // and what a start leaves kept join alike.
    let held = list
        .iter()
        .filter(|lately| lately.host && !lately.joined && ran_in(lately.began, lately.written, written))
        .min_by_key(|lately| lately.written)
        .map(|lately| (lately.written, lately.id.clone()));
    let joined_here = |id: &str| list.iter().any(|lately| lately.id == id && lately.joined);
    let earliest = kept
        .iter()
        .filter(|event| event.turn.is_some() && event.file.is_none() && !joined_here(&event.id))
        .filter(|event| ran_in(event.began, event.written.unwrap_or(event.first), written))
        .min_by_key(|event| event.written.unwrap_or(event.first))
        .filter(|event| {
            held.as_ref().is_none_or(|(at, id)| event.written.unwrap_or(event.first) < *at && event.id != *id)
        });
    if let Some((_, id)) = held.filter(|_| earliest.is_none()) {
        if let Some(turn) = list.iter_mut().find(|lately| lately.id == id) {
            turn.joined = true;
        }
        return (id, Found::Held);
    }
    if let Some(event) = earliest {
        let id = event.id.clone();
        list.retain(|lately| lately.id != id);
        list.push(Lately {
            id: id.clone(),
            turn: event.turn.clone(),
            began: event.began,
            host: true,
            written: event.written.unwrap_or(event.first),
            joined: true,
        });
        return (id, Found::Kept);
    }
    list.push(Lately { id: fresh.to_string(), turn: None, began: None, host: false, written, joined: false });
    (fresh.to_string(), Found::Fresh)
}

/// The event the host's word that the turn `turn` of `session` of `login`,
/// which began at `began` where known and ended at `ended`, ended in a
/// refusal is of: the one it was of where it was told before; else the
/// earliest run of records written in it joined by no turn yet, held or
/// among `kept`, the events kept of the session; else `fresh`, held to be
/// joined.
#[allow(clippy::too_many_arguments)]
pub(super) fn host(
    joining: &mut Joining,
    login: &LoginId,
    session: &str,
    turn: &str,
    began: Option<jiff::Timestamp>,
    ended: jiff::Timestamp,
    fresh: &str,
    kept: &[Event],
) -> (String, Found) {
    let list = joining.entry((login.clone(), session.to_string())).or_default();
    tidy(list, jiff::Timestamp::now());
    if let Some(told) = list.iter().find(|lately| lately.turn.as_deref() == Some(turn)) {
        return (told.id.clone(), Found::Held);
    }
    // The earliest of those held and those kept, as `file` takes them.
    let held = list
        .iter()
        .filter(|lately| !lately.host && !lately.joined && ran_in(began, ended, lately.written))
        .min_by_key(|lately| lately.written)
        .map(|lately| (lately.written, lately.id.clone()));
    let joined_here = |id: &str| list.iter().any(|lately| lately.id == id && lately.joined);
    let earliest = kept
        .iter()
        .filter(|event| event.file.is_some() && event.turn.is_none() && !joined_here(&event.id))
        .filter(|event| ran_in(began, ended, event.written.unwrap_or(event.first)))
        .min_by_key(|event| event.written.unwrap_or(event.first))
        .filter(|event| {
            held.as_ref().is_none_or(|(at, id)| event.written.unwrap_or(event.first) < *at && event.id != *id)
        });
    if let Some((_, id)) = held.filter(|_| earliest.is_none()) {
        if let Some(run) = list.iter_mut().find(|lately| lately.id == id) {
            run.joined = true;
            run.turn = Some(turn.to_string());
        }
        return (id, Found::Held);
    }
    if let Some(event) = earliest {
        let id = event.id.clone();
        list.retain(|lately| lately.id != id);
        list.push(Lately {
            id: id.clone(),
            turn: Some(turn.to_string()),
            began,
            host: false,
            written: event.written.unwrap_or(event.first),
            joined: true,
        });
        return (id, Found::Kept);
    }
    list.push(Lately {
        id: fresh.to_string(),
        turn: Some(turn.to_string()),
        began,
        host: true,
        written: ended,
        joined: false,
    });
    (fresh.to_string(), Found::Fresh)
}

/// Holds again what the events kept say was told lately one way, or joined
/// to a turn, as a node that starts finds them.
pub(super) fn held_again(joining: &mut Joining, events: &[Event]) {
    let now = jiff::Timestamp::now();
    for event in events {
        let written = event.written.unwrap_or(event.first);
        if now.duration_since(written) > HELD_FOR {
            continue;
        }
        let both = event.turn.is_some() && event.file.is_some();
        let list = joining.entry((event.login.clone(), event.session.clone())).or_default();
        if list.iter().any(|lately| lately.id == event.id) {
            continue;
        }
        list.push(Lately {
            id: event.id.clone(),
            turn: event.turn.clone(),
            began: event.began,
            host: event.turn.is_some() && event.file.is_none(),
            written,
            joined: both,
        });
    }
}
