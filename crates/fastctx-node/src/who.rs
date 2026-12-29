//! `fastctx w` on this machine: each resident living here, here now or not,
//! its latest action; and every job still running here, whoever started it.

use fastctx_platform::sync::Mutex;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::layout::WorldDir;
use fastctx_types::residents::{Activity, Moved};
use fastctx_types::town::{ResidentNow, RunningJob, WhoReply};
use fastctx_types::{MachineName, TownName};

use crate::jobs::first_line;
use crate::residents::{Former, OnRecord, last_action};

/// Each conversation's last action as last read, with how many times its
/// actions had been written then (`activity::actions_versions`): read again
/// only once that moved. The World an interface shows reads every
/// conversation's each time anything changes (`crate::shown`); a machine of
/// hundreds of them read as many rows a second while it worked.
static LAST: LazyLock<Mutex<Last>> = LazyLock::new(Default::default);

/// Each conversation's last action and its actions' version then, by world
/// and conversation (`LAST`).
type Last = HashMap<(PathBuf, String), (u64, Option<fastctx_types::residents::Action>)>;

/// `resident`'s last action, from `LAST` while its actions were written as
/// many times as `versions` says, else read and kept.
fn last_action_known(
    world: &WorldDir,
    resident: &fastctx_types::ResidentId,
    versions: Option<&HashMap<String, u64>>,
) -> io::Result<Option<fastctx_types::residents::Action>> {
    let Some(versions) = versions else { return last_action(world, resident) };
    let version = versions.get(resident.as_str()).copied().unwrap_or(0);
    let key = (world.path().to_path_buf(), resident.as_str().to_string());
    if let Some((kept, action)) = LAST.lock().get(&key)
        && *kept == version
    {
        return Ok(action.clone());
    }
    let action = last_action(world, resident)?;
    LAST.lock().insert(key, (version, action.clone()));
    Ok(action)
}

pub fn who(
    world: &WorldDir,
    machine: &MachineName,
    everyone: impl IntoIterator<Item = OnRecord>,
    former: Vec<Former>,
    all: bool,
    town: Option<&TownName>,
) -> io::Result<WhoReply> {
    let mut residents = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut eligible = Vec::new();
    for resident in everyone {
        seen.insert(resident.id.as_str().to_string());
        if town.is_some_and(|town| resident.town.as_ref() != Some(town)) {
            continue;
        }
        // Without `all`, only those busy here are listed: told from what is
        // already in hand, before anything of theirs is read from disk.
        if !all && (!resident.here || resident.now.as_ref().is_some_and(|now| now.activity != Activity::Busy)) {
            continue;
        }
        eligible.push(resident);
    }
    // How often each eligible conversation's actions were written, looked up by primary key.
    let versions = if eligible.is_empty() {
        Some(HashMap::new())
    } else {
        crate::residents::activity::actions_versions(world, eligible.iter().map(|resident| resident.id.as_str()))
            .unwrap_or(None)
    };
    for resident in eligible {
        let last_action = last_action_known(world, &resident.id, versions.as_ref())?;
        // A conversation the World started is listed from its first words on;
        // a session the user opened elsewhere once it has done something here.
        // A first World run is already work before it has an action result.
        let participated = last_action.is_some()
            || resident.about.world_managed()
            || matches!(resident.about.origin, fastctx_types::residents::Origin::Colleague { .. })
            || resident.now.as_ref().is_some_and(|now| now.last_tool_at.is_some() || now.desk || !now.owed.is_empty())
            || read_dir(&world.conversation(&resident.id).jobs())?
                .iter()
                .any(|path| path.extension().is_some_and(|ext| ext == "json"));
        if !participated {
            continue;
        }
        residents.push(ResidentNow {
            turn_queued: false,
            team_goal: None,
            opened_by: None,
            source: None,
            about: resident.about,
            entered_at: resident.entered_at,
            town: resident.town,
            here: resident.here,
            now: resident.now,
            last_action,
            tools: Vec::new(),
            moved: None,
            removed: resident.removed,
            benched: false,
            sealed: resident.sealed,
            stopped: resident.stopped,
            paused: None,
        });
    }
    // What is kept of conversations gone from here goes with them.
    if all && town.is_none() {
        LAST.lock().retain(|(at, id), _| at != world.path() || seen.contains(id));
    }
    // Those who moved away are listed in the town they left, with all: once,
    // as they last left it, with what they last did there.
    if all && let Some(town) = town {
        let mut left: Vec<Former> = Vec::new();
        for former in former.into_iter().filter(|former| former.town.as_ref() == Some(town)) {
            match left.iter_mut().find(|prior| prior.id == former.id) {
                Some(prior) if prior.at < former.at => *prior = former,
                Some(_) => {}
                None => left.push(former),
            }
        }
        for former in left {
            let directory = world.conversation(&former.id);
            let about = crate::residents::read_about(&directory)?;
            let places = crate::residents::read_places(&directory, &about)?;
            if places.now() == Some(town) {
                continue;
            }
            let mut last_action = None;
            for (from, until) in places.spans(Some(town)).into_iter().rev() {
                last_action = crate::residents::last_action_before(&directory.actions(), Some(from), until)?;
                if last_action.is_some() {
                    break;
                }
            }
            let now = crate::residents::read_now(&directory)?;
            if last_action.is_none()
                && !matches!(about.origin, fastctx_types::residents::Origin::Colleague { .. })
                && now.as_ref().is_none_or(|now| now.last_tool_at.is_none())
            {
                continue;
            }
            residents.push(ResidentNow {
                turn_queued: false,
                team_goal: None,
                opened_by: None,
                source: None,
                about,
                entered_at: None,
                town: former.town,
                here: false,
                now: None,
                last_action,
                tools: Vec::new(),
                removed: crate::residents::removal(world, &former.id)?,
                moved: Some(Moved { to: former.to, at: former.at }),
                benched: false,
                sealed: None,
                stopped: None,
                paused: None,
            });
        }
    }
    let mut jobs: Vec<RunningJob> =
        crate::job_index::running(world)?.into_iter().map(|(job, _)| running_job(job)).collect();
    if let Some(town) = town {
        jobs.retain(|job| job.town.as_ref() == Some(town));
    }
    jobs.sort_by_key(|job| job.started_at);
    Ok(WhoReply { machine: machine.clone(), residents, jobs, history: None, busy: None })
}

/// Marks what `reply` shows that works for no account `acting` works for,
/// as this computer's views of its hubs say.
pub(crate) fn mark_others(node: &crate::Node, acting: &Acting, reply: &mut fastctx_types::town::WorldWho) {
    reply.mark_others(
        |account| node.serves(acting, &account.hub, &account.account),
        |machine, source| {
            node.links()
                .iter()
                .filter(|link| source.is_none_or(|source| link.membership().id == source.hub))
                .flat_map(|link| {
                    let hub = link.membership().id.clone();
                    let logins = link.view().member(machine).map(|member| member.logins.clone());
                    logins.into_iter().flatten().map(move |account| HubAccount { hub: hub.clone(), account })
                })
                .collect()
        },
    );
}

/// The jobs in one resident's `jobs` directory that have not ended.
/// How a running job is listed (`crate::job_index::running`).
pub(crate) fn running_job(job: fastctx_types::run::JobRecord) -> RunningJob {
    let account = job.on.and_then(|on| on.account).or(job.account);
    RunningJob {
        source: None,
        job: job.id,
        town: job.town,
        machine: job.machine,
        owner: job.owner,
        started_at: job.started_at,
        pid: job.pid,
        command: first_line(&job.script),
        output: job.output,
        stderr: job.stderr,
        account,
        exited: job.exit.as_ref().map(|exit| exit.status),
        remaining: job.exit.as_ref().and(job.remaining),
    }
}

fn read_dir(path: &Path) -> io::Result<Vec<std::path::PathBuf>> {
    match fastctx_platform::disk::read_dir(path) {
        Ok(entries) => entries.map(|entry| entry.map(|entry| entry.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}
