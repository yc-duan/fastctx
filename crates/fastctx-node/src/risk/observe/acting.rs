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
        // Done for only as kept, which settled whether anything is done for
        // it: one not kept yet is done for once it is.
        let (world, id) = (node.world.clone(), event.id.clone());
        match fastctx_platform::task::blocking(move || events::event(&world, &id)).await {
            Ok(Some(kept)) if kept.off => {
                event.off = true;
                event.left = kept.left;
            }
            Ok(Some(_)) => {}
            Ok(None) => continue,
            Err(error) => {
                node.log.line(format_args!("reading the classifier's event {}: {error}", event.id));
                continue;
            }
        }
        match node.residents.about(&resident) {
            None => {
                // Its conversation is gone: the subjects it had as it was
                // first acted on are paused all the same, named as its
                // archive keeps it where they were not kept before, and
                // nothing more can be done once they are.
                count("gone");
                let off = event.off;
                if !off && event.subjects.is_none() && !event.paused {
                    match named_after(node, &event, &resident).await {
                        Ok(Named::Subjects(subjects)) => event.subjects = Some(subjects),
                        // Sealed in another login, it was not this event's
                        // conversation, which may come yet.
                        Ok(Named::Other) => {
                            count("mismatched");
                            event.not_of.insert(resident.clone());
                            event.resident = None;
                        }
                        Ok(Named::Later) => {}
                        Ok(Named::Unknown) => {
                            event.left = Some(format!("{resident} is no longer here, and whom it paused was not kept"));
                        }
                        Err(error) => node.log.line(format_args!(
                            "reading whom the classifier's event {} pauses from its archive: {error}",
                            event.id
                        )),
                    }
                }
                if !off
                    && !event.paused
                    && let Some(subjects) = event.subjects.clone()
                    && let Ok(claude) = "claude".parse::<AgentName>()
                    && trip_all(node, &claude, &event, &subjects).await
                {
                    event.paused = true;
                }
                if event.paused {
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
    // Judged as it was first kept: its login's automatic pausing was off.
    if event.off {
        count("unwatched");
        return;
    }
    // Whom it pauses is kept before anything is done for it, so a node
    // stopped after the seal, or a conversation deleted meanwhile, pauses
    // those it named and no other; one not kept is named again next pass,
    // and none is paused before it is.
    if event.subjects.is_none() && !event.paused {
        match keep_subjects(node, event, crate::risk::subjects_of(node, about)).await {
            Some(kept) if kept.off => {
                event.off = true;
                event.left = kept.left;
                return;
            }
            Some(kept) => event.subjects = kept.subjects,
            None => {}
        }
    }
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
    if !event.paused
        && let Some(subjects) = event.subjects.clone()
        && trip_all(node, &about.host.agent, event, &subjects).await
    {
        count("paused");
        event.paused = true;
    }
}

/// Keeps `named` as whom `event` pauses, unless a keeping before named them
/// first: whom it pauses as kept, which every pass and the host's word then
/// pause alike; none where that could not be kept.
async fn keep_subjects(node: &Arc<Node>, event: &Event, named: Vec<Subject>) -> Option<Event> {
    let world = node.world.clone();
    let mut kept = event.clone();
    kept.subjects = Some(named);
    let stored =
        fastctx_platform::task::blocking(move || events::keep_events(&world, std::slice::from_ref(&kept))).await;
    match stored {
        Ok(stored) => stored.into_iter().next(),
        Err(error) => {
            node.log.line(format_args!("keeping whom the classifier's event {} pauses: {error}", event.id));
            None
        }
    }
}

/// Whom an event of a conversation gone since pauses, as far as can be told.
enum Named {
    Subjects(Vec<Subject>),
    /// The conversation was sealed in another login.
    Other,
    /// Its archive is being made yet: named once it is.
    Later,
    /// Nothing keeps it.
    Unknown,
}

/// Whom `event`, of the conversation `resident` gone since, pauses: as kept
/// with it, though reading that back failed as it was kept; else as the
/// archive of the conversation's seal keeps the conversation, the one
/// archive it has whichever event it was made for, kept with the event
/// first. A conversation sealed in another login is not the event's; one
/// whose archive is being made is named once it is; an error where it could
/// not be read or kept, so it is named again next pass.
async fn named_after(node: &Arc<Node>, event: &Event, resident: &ResidentId) -> std::io::Result<Named> {
    let (world, id) = (node.world.clone(), event.id.clone());
    let kept = fastctx_platform::task::blocking(move || events::event(&world, &id)).await?;
    if let Some(subjects) = kept.and_then(|kept| kept.subjects) {
        return Ok(Named::Subjects(subjects));
    }
    let (world, gone, login) = (node.world.clone(), resident.clone(), event.login.clone());
    let making = node.risk.archiving.lock().contains(resident);
    let (seal, about) = fastctx_platform::task::blocking(move || -> std::io::Result<_> {
        Ok((
            crate::risk::seal_of_gone(&world, &gone, &login, making)?,
            crate::risk::archived_about(&world, &gone, &login)?,
        ))
    })
    .await?;
    let about = match (seal, about) {
        (crate::risk::SealOfGone::Other, _) => return Ok(Named::Other),
        (_, Some(about)) => about,
        (crate::risk::SealOfGone::Making, None) => return Ok(Named::Later),
        (crate::risk::SealOfGone::Else, None) => return Ok(Named::Unknown),
    };
    match keep_subjects(node, event, crate::risk::subjects_of(node, &about)).await.and_then(|kept| kept.subjects) {
        Some(subjects) => Ok(Named::Subjects(subjects)),
        None => Err(std::io::Error::other("whom it pauses could not be kept")),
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
/// of. The event is kept before anything is done for it, which settles
/// whether anything is; one that could not be kept is told again later.
async fn take_report(node: &Arc<Node>, report: &Report) -> Result<(), String> {
    // The session its turn ran in: as the host's word named it, or as the
    // turn's own record keeps it where the word named none.
    let about = &report.about;
    let session = match about.session.clone() {
        Some(session) => session,
        None => {
            let (directory, turn) = (node.world.conversation(&report.resident), report.turn.clone());
            fastctx_platform::task::blocking(move || crate::delivery::session(&directory, &turn))
                .await
                .map_err(|error| format!("reading the session of its turn: {error}"))?
                .ok_or("its session is not known yet")?
        }
    };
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
    // Kept before anything is done for it, which settles whether anything
    // is (`events::keep_events`): one that could not be kept is told again,
    // and nothing is done for it before.
    let kept = {
        let (world, event) = (world.clone(), event.clone());
        fastctx_platform::task::blocking(move || events::keep_events(&world, std::slice::from_ref(&event)))
            .await
            .map_err(|error| format!("keeping its event: {error}"))?
    };
    let mut event = kept.into_iter().next().unwrap_or(event);
    if event.resident.as_ref() == Some(&report.resident) && !event.done() {
        act(node, &mut event, about, &report.resident).await;
    }
    if !event.done() {
        node.risk.redo.lock().insert(event.id.clone());
    }
    fastctx_platform::task::blocking(move || events::keep_events(&world, &[event]))
        .await
        .map(|_| ())
        .map_err(|error| format!("keeping its event: {error}"))
}
