//! Details read on the machine that holds the resident or job.

use std::io;
use std::sync::Arc;

use fastctx_hands::run::record;
use fastctx_types::access::{Acting, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use fastctx_types::remote::RemoteCall;
use fastctx_types::residents::{MessageKind, MessageLine};
use fastctx_types::town::{CurrentTool, Looked, LookedUp, ResidentDetail, ResidentNow};
use fastctx_types::{Address, JobId, ResidentId};

use crate::Node;
use crate::activity::entries;
use crate::residents::OnRecord;

// Twenty action lines provide the recent working context; the named file
// retains the complete record (`world-town.md`).
const ACTIONS: usize = 20;

/// Each of `ids`, on this machine and on each machine whoever asks
/// (`acting`) may look at: all of them at once, each answered in its place.
pub async fn look(
    node: &Arc<Node>,
    acting: &Acting,
    works_here: bool,
    ids: Vec<String>,
    machine: Option<&Written>,
) -> Vec<LookedUp> {
    futures_util::future::join_all(ids.into_iter().map(|id| look_one(node, acting, works_here, id, machine))).await
}

/// The machines that may hold `id` of those `acting` may look at: where a
/// hub tells a job of that id running on one, that machine, a job being on
/// one machine alone, and every machine a hub tells nothing of; all of them
/// otherwise: a conversation's jobs may run on any machine, one just begun
/// told by none yet, and a job that ended is told by none.
fn holders(node: &Node, acting: &Acting, id: &str) -> Vec<crate::around::Reachable> {
    let machines = crate::around::reachable_each(node, acting, Purpose::Look);
    let mut afoots = std::collections::HashMap::new();
    let mut named = false;
    let mut chosen = Vec::new();
    let mut untold = Vec::new();
    for machine in machines {
        let link = &machine.link;
        let view = link.view();
        let told =
            matches!(link.status(), fastctx_net::link::Status::Online { .. }) && link.afoot_ready() && view.afoot;
        let member = view.machines().find(|member| member.key == machine.key).map(|member| member.name.clone());
        let afoot = match (told, member) {
            (true, Some(member)) => {
                afoots.entry(link.membership().id.clone()).or_insert_with(|| link.afoot_now()).get(&member).cloned()
            }
            _ => None,
        };
        drop(view);
        match afoot {
            Some(afoot) => {
                if afoot.seen.jobs.keys().any(|job| job.as_str() == id) {
                    named = true;
                    chosen.push(machine);
                }
            }
            None => untold.push(machine),
        }
    }
    if !named {
        return crate::around::reachable_each(node, acting, Purpose::Look);
    }
    chosen.extend(untold);
    chosen
}

/// `id`, as `look` finds it.
async fn look_one(
    node: &Arc<Node>,
    acting: &Acting,
    works_here: bool,
    id: String,
    machine: Option<&Written>,
) -> LookedUp {
    let mut found = Vec::new();
    let mut unasked = Vec::new();
    let mut jobs = Vec::new();
    // This machine answers for itself to whoever works on it
    // (`around::works_here`); to an account only assisted here, of its own
    // conversations alone; and to no one at all when it is a managed
    // machine (`world-network.md`, 一个居民替谁干活).
    let local = machine.is_some_and(|at| node.is_here(at));
    if (machine.is_none() || local) && !crate::managed::is_managed(node) {
        match look_here(node, &id).await {
            Ok((here, work)) if works_here => {
                found.extend(crate::admission::seen::looked_here(node, acting, here));
                jobs.extend(work);
            }
            Ok((here @ Some(Looked::Resident(_)), _)) => {
                found.extend(crate::admission::seen::looked_here(node, acting, here));
            }
            Ok(_) => {}
            Err(error) if works_here => unasked.push(format!("{} ({error})", node.machine())),
            Err(_) => {}
        }
    }
    // A command is on one machine alone: found here, no other is asked.
    // A conversation's commands may have run on others, which are.
    let here_alone = found.iter().any(|looked| matches!(looked, Looked::Job { .. }));
    let mut one = LookedUp { id: id.clone(), found, unasked, jobs };
    if !here_alone && !local {
        // Asked as each account whoever asks works for, which a machine
        // shows its own conversations apart; of the machines that may hold
        // it, where the hubs tell what is afoot (`holders`).
        let machines = if let Some(at) = machine {
            crate::around::reachable_each(node, acting, Purpose::Look)
                .into_iter()
                .filter(|one| {
                    at.hub.as_ref().is_none_or(|hub| one.link.hub_name() == *hub)
                        && one.link.view().same(&one.name, &at.name)
                })
                .collect()
        } else {
            holders(node, acting, &id)
        };
        let heard =
            crate::around::ask_known(machines, |_| RemoteCall::Look { id: id.clone() }, crate::around::SEARCHED).await;
        for answers in fastctx_net::around::answers::collect(heard) {
            answers.look(&mut one);
        }
    }
    // A command of a conversation whose machine is away: as the copy
    // here holds its record (§28.33).
    // Asked by this machine's own user only: a caller acting for some
    // accounts reads no copy kept for another's (QQ02).
    if matches!(acting, Acting::Here)
        && works_here
        && machine.is_none_or(|at| at.hub.is_none())
        && !one.found.iter().any(|looked| matches!(looked, Looked::Job { .. }))
        && let Ok(job) = JobId::try_from(id.as_str())
        && let Some(record) = fastctx_platform::roles::in_place("looking a job up in the copies here", || {
            crate::timeline::copy::job(node, &job)
        })
        && machine.is_none_or(|at| at.name == record.machine)
    {
        one.found.push(Looked::Job { record: Box::new(record), source: None });
    }
    one.attach_jobs();
    one
}

pub async fn look_here(
    node: &Arc<Node>,
    id: &str,
) -> Result<(Option<Looked>, Vec<fastctx_types::town::RunningJob>), Failure> {
    if id.len() > 256 {
        return Err(Failure::not_run("a detail ID may hold at most 256 bytes"));
    }
    let record = id
        .parse::<fastctx_types::ResidentId>()
        .ok()
        .filter(|parsed| parsed.as_str() == id)
        .and_then(|parsed| node.residents.on_record(&parsed));
    let tools = record.as_ref().map(|r| node.watchers.tools(&r.id)).unwrap_or_default();
    let (world, id) = (node.world.clone(), id.to_string());
    fastctx_platform::task::spawn_blocking(move || {
        Ok::<_, io::Error>((read_here(&world, &id, record.as_ref(), tools)?, jobs_for(&world, &id)?))
    })
    .await
    .map_err(|error| Failure::new(format!("reading details: {error}")))?
    .map_err(|error| Failure::new(format!("reading details: {error}")))
}

pub(crate) fn read_here(
    world: &WorldDir,
    id: &str,
    record: Option<&OnRecord>,
    tools: Vec<CurrentTool>,
) -> io::Result<Option<Looked>> {
    // Hex-only job suffixes also satisfy the legacy resident-id grammar.
    // Resolve the typed job id before trying a resident with that spelling.
    if let Ok(job) = JobId::try_from(id) {
        for parent in world.job_parents()? {
            for resident in entries(&parent)? {
                let path = resident.join("jobs").join(format!("{job}.json"));
                if fastctx_platform::disk::is_there(&path) {
                    return Ok(Some(Looked::Job { source: None, record: Box::new(record::read(&path)?) }));
                }
            }
        }
    }
    if ResidentId::try_from(id).is_ok() {
        let Some(record) = record else { return Ok(None) };
        let directory = world.conversation(&record.id);
        let (actions, actions_total) = crate::residents::activity::recent_actions(&directory, ACTIONS)?;
        let messages: Vec<MessageLine> = crate::residents::activity::lines(&directory.messages())?;
        let asked = messages.iter().find_map(|line| match &line.what {
            MessageKind::Asked { text, .. } => Some(text.clone()),
            _ => None,
        });
        let answers = messages.into_iter().filter(|line| matches!(line.what, MessageKind::Ended { .. })).collect();
        let owner = Address { machine: record.about.machine.clone(), resident: record.id.clone() };
        let mut jobs: Vec<_> =
            crate::job_index::running(world)?.into_iter().map(|(job, _)| crate::who::running_job(job)).collect();
        jobs.retain(|job| job.owner == owner);
        jobs.sort_by_key(|job| job.started_at);
        Ok(Some(Looked::Resident(Box::new(ResidentDetail {
            resident: ResidentNow {
                former_hosts: None,
                turn_queued: false,
                team_goal: None,
                opened_by: None,
                source: None,
                last_action: actions.last().cloned(),
                about: record.about.clone(),
                entered_at: record.entered_at,
                town: record.town.clone(),
                here: record.here,
                now: record.now.clone(),
                tools,
                moved: None,
                removed: record.removed,
                benched: false,
                sealed: record.sealed.clone(),
                stopped: record.stopped.clone(),
                paused: None,
            },
            records: directory.path().to_string_lossy().into_owned(),
            actions,
            actions_total,
            asked,
            answers,
            goal_reports: crate::goals::reports::recent(&directory)?,
            jobs,
        }))))
    } else {
        Ok(None)
    }
}

pub(crate) fn jobs_for(world: &WorldDir, id: &str) -> io::Result<Vec<fastctx_types::town::RunningJob>> {
    if JobId::try_from(id).is_ok() || ResidentId::try_from(id).is_err() {
        return Ok(Vec::new());
    }
    let mut jobs: Vec<_> =
        crate::job_index::running(world)?.into_iter().map(|(job, _)| crate::who::running_job(job)).collect();
    jobs.retain(|job| job.owner.resident().is_some_and(|owner| owner.resident.as_str() == id));
    Ok(jobs)
}
