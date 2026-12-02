//! What an event does: its conversation is sealed, then every subject the
//! conversation had as the event was first acted on is paused on its login,
//! once each, what was done kept with the event. The host's word that a
//! turn ended in a refusal does so at once; what it could not do is done
//! again, by the observer where the event was kept and by telling the word
//! again where it was not.

use super::events::{self, Event};
use super::join;
use super::observer::Observer;
use super::watch::count;
use crate::Node;
use fastctx_types::residents::About;
use fastctx_types::risk::Subject;
use fastctx_types::{AgentName, ResidentId};
use std::sync::Arc;

/// The most of the host's words held to be told again.
const REPORTS_HELD: usize = 1024;

/// The host's word that the turn `turn` of `resident` ended in a refusal,
/// of `category` where it said, the turn having begun at `began` where it
/// was known and ended at `ended`.
#[derive(Clone)]
pub(crate) struct Report {
    pub(crate) resident: ResidentId,
    pub(crate) about: About,
    pub(crate) turn: String,
    pub(crate) category: Option<String>,
    pub(crate) began: Option<jiff::Timestamp>,
    pub(crate) ended: jiff::Timestamp,
}

/// Acts on each event of `events`; an event whose conversation works in
/// another login is not that conversation's, and one whose conversation is
/// gone is done with.
pub(crate) async fn act_on(node: &Arc<Node>, observer: &mut Observer, events: Vec<Event>) {
    for mut event in events {
        let Some(resident) = event.resident.clone() else { continue };
        match node.residents.about(&resident) {
            None => {
                // Its conversation is gone: the subjects it had as it was
                // first acted on are paused all the same, where they are
                // known, and nothing more can be done once they are.
                count("gone");
                if !event.paused
                    && let Some(subjects) = event.subjects.clone()
                    && let Ok(claude) = "claude".parse::<AgentName>()
                    && trip_all(node, &claude, &event, &subjects).await
                {
                    event.paused = true;
                }
                if event.paused || event.subjects.is_none() {
                    event.left = Some(format!("{resident} is no longer here"));
                }
            }
            Some((about, _)) => match of_login(node, &about, &event) {
                Some(true) => act(node, &mut event, &about, &resident).await,
                Some(false) => {
                    count("mismatched");
                    node.log.line(format_args!(
                        "the classifier's event {} is of session {}, which {resident} has in another login",
                        event.id, event.session
                    ));
                    event.not_of.insert(resident.clone());
                    event.resident = None;
                }
                // Its login cannot be told now: looked at again later.
                None => {
                    count("login_unknown");
                    continue;
                }
            },
        }
        let (world, id) = (node.world.clone(), event.id.clone());
        let mut working = std::mem::take(observer);
        let (back, kept) = fastctx_platform::task::blocking(move || {
            let kept = working.finished(&world, event);
            (working, kept)
        })
        .await;
        *observer = back;
        if let Err(error) = kept {
            node.log.line(format_args!("keeping what was done for the classifier's event {id}: {error}"));
        }
    }
}

/// Whether `event` is of the login `about` works in: none where that
/// cannot be told now.
fn of_login(node: &Node, about: &About, event: &Event) -> Option<bool> {
    match &about.login {
        Some(login) => Some(*login == event.login),
        None => crate::usage::login_dir(node, about).map(|dir| crate::homes::same_dir(&dir, &event.dir)),
    }
}

/// Seals the conversation of `event`, then pauses each of its subjects, as
/// far as each goes: from the seal on the conversation takes nothing new,
/// however long pausing its subjects takes.
async fn act(node: &Arc<Node>, event: &mut Event, about: &About, resident: &ResidentId) {
    if !event.sealed {
        match node.risk.seal(node, resident, &event.login, &event.id).await {
            Ok(()) => {
                count("sealed");
                event.sealed = true;
            }
            Err(failure) => node
                .log
                .line(format_args!("sealing {resident} for the classifier's event {}: {}", event.id, failure.message)),
        }
    }
    if !event.paused {
        let named = event.subjects.is_none();
        let subjects = event.subjects.get_or_insert_with(|| crate::risk::subjects_of(node, about)).clone();
        // Whom it pauses is kept before any is paused, so a node stopped
        // between two pauses pauses no other; paused all the same where it
        // could not be kept.
        if named {
            let (world, kept) = (node.world.clone(), event.clone());
            if let Err(error) =
                fastctx_platform::task::blocking(move || events::keep_events(&world, std::slice::from_ref(&kept))).await
            {
                node.log.line(format_args!("keeping whom the classifier's event {} pauses: {error}", event.id));
            }
        }
        if trip_all(node, &about.host.agent, event, &subjects).await {
            count("paused");
            event.paused = true;
        }
    }
}

/// Pauses each of `subjects` on the login of `event`, of `agent`: whether
/// each was. A conversation that works for no one has none to pause.
async fn trip_all(node: &Arc<Node>, agent: &AgentName, event: &Event, subjects: &[Subject]) -> bool {
    if subjects.is_empty() {
        count("no_subject");
    }
    let mut all = true;
    for subject in subjects {
        if let Err(failure) =
            node.risk.trip(node, agent, &event.dir, event.login.clone(), subject.clone(), &event.id).await
        {
            all = false;
            node.log.line(format_args!("pausing for the classifier's event {}: {}", event.id, failure.message));
        }
    }
    all
}

/// The host told that a turn ended in a refusal (`Report`): its event is
/// kept, its conversation sealed and its subjects paused at once; a word
/// that could not be taken in whole is told again later.
pub(crate) async fn reported(node: &Arc<Node>, report: Report) {
    if let Err(error) = take_report(node, &report).await {
        node.log.line(format_args!(
            "taking in that {}'s turn {} ended in a refusal: {error}; taken again soon",
            report.resident, report.turn
        ));
        let mut held = node.risk.reports.lock();
        if held.len() >= REPORTS_HELD {
            held.remove(0);
        }
        held.push(report);
    }
}

/// Tells again the host's words that could not be taken in whole.
pub(crate) async fn reported_again(node: &Arc<Node>) {
    let reports = std::mem::take(&mut *node.risk.reports.lock());
    for report in reports {
        reported(node, report).await;
    }
}

/// Takes in the host's word `report`: a turn that ended before its login
/// was watched is history; the same turn told again is of the event it was
/// of. The event is kept before anything is done for it, and done for
/// whether or not it could be kept.
async fn take_report(node: &Arc<Node>, report: &Report) -> Result<(), String> {
    let about = &report.about;
    let Some(session) = about.session.clone() else { return Err("its session is not known yet".into()) };
    let Some(dir) = crate::usage::login_dir(node, about) else { return Err("its login is not known here yet".into()) };
    let login = match about.login.clone() {
        Some(login) => login,
        None => {
            let (working, agent, place) = (node.clone(), about.host.agent.clone(), dir.clone());
            fastctx_platform::task::blocking(move || crate::logins::ids::of(&working, &agent, &place))
                .await
                .map_err(|error| format!("naming its login: {error}"))?
        }
    };
    let world = node.world.clone();
    // A login the observer has not watched yet is watched from this turn,
    // or from when this node started, whichever is later: a turn of a node
    // before, told again now, makes nothing before it new.
    let since = {
        let from = report.began.unwrap_or(report.ended).max(node.started);
        let (world, login) = (world.clone(), login.clone());
        fastctx_platform::task::blocking(move || events::arm(&world, &login, from))
            .await
            .map_err(|error| format!("reading since when its login is watched: {error}"))?
    };
    if report.ended < since {
        count("history");
        return Ok(());
    }
    let told = {
        let (world, login, session, turn) = (world.clone(), login.clone(), session.clone(), report.turn.clone());
        fastctx_platform::task::blocking(move || events::turn_of(&world, &login, &session, &turn))
            .await
            .map_err(|error| format!("reading the event of its turn: {error}"))?
    };
    let id = match told {
        Some(id) => {
            count("told_again");
            id
        }
        None => {
            let fresh = events::named(&["host", login.as_str(), &session, &report.turn]);
            // A run of its records read longer ago than is held, or before the
            // node started, is found among what is kept of the session.
            let kept = {
                let (world, login, session) = (world.clone(), login.clone(), session.clone());
                fastctx_platform::task::blocking(move || events::of_session(&world, &login, &session))
                    .await
                    .map_err(|error| format!("reading the events of its session: {error}"))?
            };
            let (id, found) = join::host(
                &mut node.risk.reported.lock(),
                &login,
                &session,
                &report.turn,
                report.began,
                report.ended,
                &fresh,
                &kept,
            );
            count(match found {
                join::Found::Held => "joined",
                join::Found::Kept => "joined_kept",
                join::Found::Fresh => "reported",
            });
            id
        }
    };
    let kept = {
        let (world, id) = (world.clone(), id.clone());
        fastctx_platform::task::blocking(move || events::event(&world, &id))
            .await
            .map_err(|error| format!("reading its event: {error}"))?
    };
    let mut event = kept.unwrap_or_else(|| Event::new(id.clone(), &login, &dir, &session, report.ended));
    if event.resident.is_none() && !event.not_of.contains(&report.resident) {
        event.resident = Some(report.resident.clone());
    }
    if event.turn.is_none() {
        event.turn = Some(report.turn.clone());
        event.began = report.began;
        event.took("refused", report.category.clone(), None);
    }
    // Kept before anything is done for it, so what it does names an event
    // kept; done for all the same where it could not be.
    let first = {
        let (world, event) = (world.clone(), event.clone());
        fastctx_platform::task::blocking(move || events::keep_events(&world, std::slice::from_ref(&event))).await
    };
    if event.resident.as_ref() == Some(&report.resident) && !event.done() {
        act(node, &mut event, about, &report.resident).await;
    }
    if !event.done() {
        node.risk.redo.lock().insert(event.id.clone());
    }
    let after = fastctx_platform::task::blocking(move || events::keep_events(&world, &[event])).await;
    first.and(after).map_err(|error| format!("keeping its event: {error}"))
}
