//! Joins the host's word that a turn ended in a refusal and the run of
//! records of the same refusal into one event: one of each, of the same
//! login and session, the run's first trace written while the turn ran, or,
//! where when the turn began is not known, within two minutes of its end.
//! A turn told of again is of the event it was of. What was told one way is
//! held a while for the other, by when it was written.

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
const PER_SESSION: usize = 16;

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

/// Whether a run whose first trace was written at `written` is of the turn
/// `turn` told of.
fn within(turn: &Lately, written: jiff::Timestamp) -> bool {
    match turn.began {
        Some(began) => began - SLACK <= written && written <= turn.written + SLACK,
        None => turn.written.duration_since(written).abs() <= NEAR,
    }
}

fn kept(list: &mut Vec<Lately>, now: jiff::Timestamp) {
    list.retain(|lately| now.duration_since(lately.written) <= HELD_FOR);
    if list.len() > PER_SESSION {
        list.sort_by_key(|lately| lately.written);
        let over = list.len() - PER_SESSION;
        list.drain(..over);
    }
}

/// The event a run of records of `session` of `login`, its first trace
/// written at `written`, is of: a turn the host told of that it was written
/// in, joined by no run yet; else `fresh`, held to be joined. Whether it
/// joined one.
pub(super) fn file(
    joining: &mut Joining,
    login: &LoginId,
    session: &str,
    written: jiff::Timestamp,
    fresh: &str,
) -> (String, bool) {
    let list = joining.entry((login.clone(), session.to_string())).or_default();
    kept(list, jiff::Timestamp::now());
    let found = list
        .iter_mut()
        .filter(|lately| lately.host && !lately.joined && within(lately, written))
        .min_by_key(|lately| lately.written.duration_since(written).abs());
    if let Some(turn) = found {
        turn.joined = true;
        return (turn.id.clone(), true);
    }
    list.push(Lately { id: fresh.to_string(), turn: None, began: None, host: false, written, joined: false });
    (fresh.to_string(), false)
}

/// The event the host's word that the turn `turn` of `session` of `login`,
/// which began at `began` where known and ended at `ended`, ended in a
/// refusal is of: the one it was of where it was told before; else the
/// last run of records written in it joined by no turn yet; else `fresh`,
/// held to be joined. Whether it is of one held.
pub(super) fn host(
    joining: &mut Joining,
    login: &LoginId,
    session: &str,
    turn: &str,
    began: Option<jiff::Timestamp>,
    ended: jiff::Timestamp,
    fresh: &str,
) -> (String, bool) {
    let list = joining.entry((login.clone(), session.to_string())).or_default();
    kept(list, jiff::Timestamp::now());
    if let Some(told) = list.iter().find(|lately| lately.turn.as_deref() == Some(turn)) {
        return (told.id.clone(), true);
    }
    let ran = Lately {
        id: fresh.to_string(),
        turn: Some(turn.to_string()),
        began,
        host: true,
        written: ended,
        joined: false,
    };
    let found = list
        .iter_mut()
        .filter(|lately| !lately.host && !lately.joined && within(&ran, lately.written))
        .max_by_key(|lately| lately.written);
    if let Some(run) = found {
        run.joined = true;
        run.turn = Some(turn.to_string());
        return (run.id.clone(), true);
    }
    list.push(ran);
    (fresh.to_string(), false)
}

/// Holds again what the events kept say was told lately one way, or joined
/// to a turn, as a node that starts finds them.
pub(super) fn held_again(joining: &mut Joining, events: &[super::events::Event]) {
    let now = jiff::Timestamp::now();
    for event in events {
        let written = match (&event.turn, event.written) {
            (_, Some(written)) => written,
            (_, None) => event.first,
        };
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
