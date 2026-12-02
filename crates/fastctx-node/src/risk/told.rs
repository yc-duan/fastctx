//! What a holder of this machine reads of the pauses Claude's safety
//! classifier set on a login of it (`agent-pause-risk-control`, 风控): each
//! from the event that first paused a subject until a holder let the pause
//! go, with the conversations sealed in it. Put together from the pauses'
//! ledger as it is asked for, and kept nowhere.

use super::{Asking, Pause, Seal, hands, key, ledger, observe};
use crate::Node;
use crate::admission::Asker;
use fastctx_types::AgentName;
use fastctx_types::access::{HubAccount, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::risk::{Cause, LetGo, PauseEvent, SealedOn, Subject};
use jiff::Timestamp;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The most events one reading tells, the newest of them.
const AT_MOST: usize = 200;
/// The most conversations one event tells as sealed in it, the first of them:
/// more than a pause ever seals, as its subject takes no turn while it holds.
const SEALED_AT_MOST: usize = 1000;

/// Reads, as `by`, the pauses the classifier set on `machine`'s login `dir`
/// of `agent`, the newest first.
pub(crate) async fn read(
    node: &Arc<Node>,
    machine: Written,
    agent: AgentName,
    dir: PathBuf,
    by: HubAccount,
) -> Result<Vec<PauseEvent>, Failure> {
    if node.is_here(&machine) {
        hands::holds(node, &by, None)?;
        let events = here(node, agent, dir).await?;
        // One no longer holding the machine once they are read is answered
        // nothing of them.
        hands::holds(node, &by, None)?;
        return Ok(events);
    }
    let link = node
        .locate(&machine)?
        .into_iter()
        .find(|link| link.membership().id == by.hub)
        .ok_or_else(|| Failure::not_run(format!("{machine} is not on the network of {}", by.account)))?;
    let answered = link
        .call(&machine.name, &by.account, Purpose::Hands, RemoteCall::RiskEvents { agent, dir })
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
    match answered? {
        RemoteReply::RiskEvents { events } => Ok(events),
        _ => Err(Failure::new(format!("{machine} answered something other than its pauses' events"))),
    }
}

/// Answers a holder's reading from another machine, let in by the door,
/// judged again here before they are read and again before they are
/// answered, as a reading of an archive is.
pub(crate) async fn answer(
    node: &Arc<Node>,
    asker: &Asker,
    agent: AgentName,
    dir: PathBuf,
) -> Result<RemoteReply, Failure> {
    let by = HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
    hands::holds(node, &by, Some(&asker.machine))?;
    let events = here(node, agent, dir).await?;
    hands::holds(node, &by, Some(&asker.machine))?;
    Ok(RemoteReply::RiskEvents { events })
}

async fn here(node: &Arc<Node>, agent: AgentName, dir: PathBuf) -> Result<Vec<PauseEvent>, Failure> {
    crate::logins::known(node, &agent, &dir)?;
    let node = node.clone();
    fastctx_platform::task::blocking(move || told(&node, &agent, &dir)).await
}

/// What was asked of one subject's use of the login, in its order: an
/// event's pausing, or a letting go.
enum Step {
    Tripped(String),
    LetGo(Option<HubAccount>),
}

/// What was asked of one subject's use of a login, each step with when it
/// was asked, where that was kept.
type Steps = Vec<(Option<Timestamp>, Step)>;

/// One pause the classifier set, as its askings tell it.
struct Run {
    at: Option<Timestamp>,
    events: Vec<String>,
    let_go: Option<LetGo>,
}

fn told(node: &Node, agent: &AgentName, dir: &Path) -> Result<Vec<PauseEvent>, Failure> {
    let failed = |what: &str, error: std::io::Error| Failure::new(format!("{what}: {error}"));
    let world = &node.world;
    let login = crate::logins::ids::of(node, agent, dir).map_err(|error| failed("naming the login", error))?;
    let (askings, pauses, seals) = ledger::told(world).map_err(|error| failed("reading the pauses' ledger", error))?;
    let seals: Vec<Seal> = seals.into_iter().filter(|seal| seal.login == login).collect();
    let pauses: BTreeMap<String, Pause> = pauses
        .into_iter()
        .filter(|pause| pause.login == login)
        .map(|pause| (key(&login, &pause.state.subject), pause))
        .collect();
    let mut told = Vec::new();
    for (subject_key, (subject, steps)) in steps_of(&login, askings) {
        for run in runs_of(steps, pauses.get(&subject_key)) {
            let mut sealed: Vec<SealedOn> = Vec::new();
            for event in &run.events {
                for seal in sealed_for(world, &seals, event).map_err(|error| failed("reading the event", error))? {
                    if sealed.iter().all(|one| one.resident != seal.resident) {
                        sealed.push(sealed_on(node, seal));
                    }
                }
            }
            sealed.sort_by_key(|one| one.at);
            sealed.truncate(SEALED_AT_MOST);
            // An event kept before its asking told when is dated by what it
            // sealed; one that tells neither is not told.
            let Some(at) = run.at.or_else(|| sealed.first().map(|one| one.at)) else { continue };
            told.push(PauseEvent { subject: subject.clone(), at, let_go: run.let_go, sealed });
        }
    }
    told.sort_by(|a, b| b.at.cmp(&a.at));
    told.truncate(AT_MOST);
    Ok(told)
}

/// What was asked of each subject's use of `login`, by the subject's key,
/// each in the order the ledger took it, whatever the clock said: a holder's
/// own pausing is no event's, and is left out.
fn steps_of(login: &LoginId, askings: Vec<Asking>) -> BTreeMap<String, (Subject, Steps)> {
    let mut steps: BTreeMap<String, (Subject, Steps)> = BTreeMap::new();
    for asking in askings.into_iter().filter(|asking| asking.login == *login) {
        let subject_key = key(login, &asking.subject);
        let step = if asking.pause {
            // An event's asking is named by its event and the subject's key
            // (`Risk::trip`).
            let event = asking
                .name
                .strip_prefix("event:")
                .and_then(|rest| rest.strip_suffix(subject_key.as_str()))
                .and_then(|rest| rest.strip_suffix(':'));
            match (asking.by.is_none(), event) {
                (true, Some(event)) => Step::Tripped(event.to_string()),
                _ => continue,
            }
        } else {
            Step::LetGo(asking.by.clone())
        };
        steps.entry(subject_key).or_insert_with(|| (asking.subject.clone(), Vec::new())).1.push((asking.at, step));
    }
    steps
}

/// The pauses the classifier set on one subject, in their order: each from
/// the first event that tripped it until it was let go. A letting go asked
/// while none was open changed nothing, and ends nothing. One the ledger
/// kept without when, as before askings told it, was let go when its pause
/// began, or as the pause last stood where that is not known either: the
/// same at each reading. One open at the end stands unless the pause, as the
/// ledger last kept it, was let go.
fn runs_of(steps: Steps, last: Option<&Pause>) -> Vec<Run> {
    let let_go = |state: &fastctx_types::risk::PauseState| -> (Timestamp, Option<HubAccount>) {
        (
            state.since,
            match &state.cause {
                Cause::Holder { hub, account, .. } => Some(HubAccount { hub: hub.clone(), account: account.clone() }),
                Cause::Event { .. } => None,
            },
        )
    };
    let ended = last.map(|pause| &pause.state).filter(|state| !state.paused);
    let stood = last.map(|pause| pause.state.since).unwrap_or(Timestamp::UNIX_EPOCH);
    let mut runs = Vec::new();
    let mut open: Option<Run> = None;
    for (at, step) in steps {
        match step {
            Step::Tripped(event) => match &mut open {
                Some(run) => run.events.push(event),
                None => open = Some(Run { at, events: vec![event], let_go: None }),
            },
            Step::LetGo(by) => {
                if let Some(mut run) = open.take() {
                    run.let_go = Some(LetGo { at: at.or(run.at).unwrap_or(stood), by });
                    runs.push(run);
                }
            }
        }
    }
    if let Some(mut run) = open {
        if let Some(state) = ended {
            let (at, by) = let_go(state);
            run.let_go = Some(LetGo { at, by });
        }
        runs.push(run);
    }
    runs
}

/// The conversations sealed for the event `event`: those whose seal keeps
/// it, or, of an event done in a conversation sealed before, the one its
/// record names.
fn sealed_for<'a>(
    world: &fastctx_types::layout::WorldDir,
    seals: &'a [Seal],
    event: &str,
) -> std::io::Result<Vec<&'a Seal>> {
    let own: Vec<&Seal> = seals.iter().filter(|seal| seal.event == event).collect();
    if !own.is_empty() {
        return Ok(own);
    }
    let resident = observe::resident_of(world, event)?;
    Ok(seals.iter().filter(|seal| Some(&seal.resident) == resident.as_ref()).collect())
}

/// A sealed conversation as a holder is told of it: by its name now where
/// it is still here, else as it was sealed.
fn sealed_on(node: &Node, seal: &Seal) -> SealedOn {
    let gone = node.residents.about(&seal.resident).is_none();
    let name =
        node.residents.now(&seal.resident).and_then(|now| now.title.or(now.first_words)).or_else(|| seal.name.clone());
    SealedOn { resident: seal.resident.clone(), at: seal.at, name, archived: seal.archived, gone }
}
