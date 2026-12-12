//! What this node holds its own work to and how it came out, gathered for
//! `fastctx doctor checks` (`fastctx_types::checks`): what this process
//! counted of itself, added to what the processes before it on this
//! machine counted (`self-checks.json`), and the files where the start, the
//! reconcilers of conversations and each login's ledger count their own.
//!
//! Each process writes its counts down under its own key ten seconds after a
//! fault or a broken rule, and every ten minutes besides; one not written for
//! half an hour is taken to have ended, and its counts are added to those of
//! the others that ended. A process that ends without warning loses what came
//! in its last ten seconds, and what it held through gates by design in its
//! last ten minutes; two writing at once can lose one another's latest.
//! Each write also adds what the process measured of its work since its last
//! one to the day it is (`days`).
//! Nothing of it leaves this machine but to an account that may work on it.

mod days;

use crate::Node;
use fastctx_net::link::CallFailure;
use fastctx_platform::Permissions;
use fastctx_platform::sync::Mutex;
use fastctx_types::access::{Acting, Purpose, Written};
use fastctx_types::checks::{Checks, DAYS, Day, Faults, LATEST};
use fastctx_types::ipc::Failure;
use fastctx_types::readings::{Readings, Violation};
use fastctx_types::remote::{RemoteCall, RemoteReply};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const FILE: &str = "self-checks.json";
/// How often this process writes its counts down, telling the others it
/// still runs.
const KEPT_EVERY: Duration = Duration::from_secs(10 * 60);
/// How long after a fault or a broken rule this process writes its counts
/// down, gathering what comes with it.
const GATHERED: Duration = Duration::from_secs(10);
/// A process whose counts were not written for this long has ended.
const ENDED_AFTER: SignedDuration = SignedDuration::from_mins(30);
/// Places of gates held over a wait outside that are kept.
const PLACES: usize = 64;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    since: Option<Timestamp>,
    /// What the processes that ended counted, added up.
    ended: Counts,
    /// What each process still running counted when it last wrote, by its
    /// key.
    running: BTreeMap<String, Running>,
    /// The upper bounds of the buckets of the days' timings.
    bounds_us: Vec<u64>,
    /// What the processes measured of their work, a day at a time.
    days: Vec<Day>,
}

#[derive(Serialize, Deserialize)]
struct Running {
    written: Timestamp,
    counts: Counts,
    // Snapshot only. A library can catch up, or leave with its network.
    #[serde(default)]
    lagging_libraries: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Counts {
    faults: Faults,
    broken: BTreeMap<String, u64>,
    held_outside: Vec<Violation>,
    held_through: BTreeMap<String, u64>,
}

impl Counts {
    /// What this process counted since it started, as `readings` of it tell.
    fn of(readings: &Readings) -> Self {
        let count = |name: &str| readings.counts.iter().find(|count| count.name == name).map_or(0, |count| count.value);
        let mut broken = BTreeMap::new();
        for violation in &readings.violations {
            *broken.entry(violation.kind.clone()).or_default() += violation.count;
        }
        let held_through = readings
            .counts
            .iter()
            .filter_map(|count| Some((count.name.strip_prefix("doing.held_through.")?.to_string(), count.value)))
            .collect();
        Counts {
            faults: Faults {
                tasks: count("tasks.faults"),
                lost: count("tasks.lasting_lost"),
                restarted: count("tasks.restarted"),
                locks_left: fastctx_platform::sync::left(),
                usage_index_differed: count("usage.day_index.differed"),
            },
            broken,
            held_outside: readings
                .violations
                .iter()
                .filter(|violation| violation.kind == "held-outside")
                .cloned()
                .collect(),
            held_through,
        }
    }

    fn add(&mut self, other: &Counts) {
        let (faults, more) = (&mut self.faults, &other.faults);
        faults.tasks += more.tasks;
        faults.lost += more.lost;
        faults.restarted += more.restarted;
        faults.locks_left += more.locks_left;
        faults.usage_index_differed += more.usage_index_differed;
        for (kind, count) in &other.broken {
            *self.broken.entry(kind.clone()).or_default() += count;
        }
        for (key, count) in &other.held_through {
            *self.held_through.entry(key.clone()).or_default() += count;
        }
        for place in &other.held_outside {
            match self.held_outside.iter_mut().find(|kept| kept.place == place.place) {
                Some(kept) => {
                    kept.count += place.count;
                    kept.worst_ms = kept.worst_ms.max(place.worst_ms);
                    if place.last > kept.last {
                        kept.last = place.last;
                        kept.doing.clone_from(&place.doing);
                    }
                }
                None => self.held_outside.push(place.clone()),
            }
        }
        self.held_outside.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.place.cmp(&b.place)));
        self.held_outside.truncate(PLACES);
    }
}

/// This process: when it started, and the key it writes its counts under.
fn this_process() -> &'static (Timestamp, String) {
    static THIS: OnceLock<(Timestamp, String)> = OnceLock::new();
    THIS.get_or_init(|| {
        let started = Timestamp::now();
        (started, format!("{}-{}", started.as_millisecond(), std::process::id()))
    })
}

/// One writer of the file at a time within the process.
static WRITING: Mutex<()> = Mutex::new(());
/// This process's readings when its measures were last written down: what
/// it gained since is added to the day at the next write.
static MEASURED: Mutex<Option<Readings>> = Mutex::new(None);
/// The World's directory, for the counts written down as the process ends.
static WORLD: OnceLock<PathBuf> = OnceLock::new();

/// What the file holds; none where there is none, and an error where it
/// cannot be read, `InvalidData` where it cannot be understood.
fn read(world: &Path) -> std::io::Result<Kept> {
    match fastctx_platform::disk::read(world.join(FILE)) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(error) => Err(error),
    }
}

/// Writes this process's counts down, adding those of the processes that
/// ended to the rest. A file that cannot be understood is set aside, not
/// written over, and counting begins anew beside it; one that cannot be read
/// now is written another time.
fn write(world: &Path) -> std::io::Result<()> {
    let _writing = WRITING.lock();
    let now = Timestamp::now();
    let mut kept = match read(world) {
        Ok(kept) => kept,
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
            let aside = world.join(format!("{FILE}.unread"));
            fastctx_platform::disk::rename(world.join(FILE), &aside)
                .map_err(|moving| std::io::Error::other(format!("{error}; setting it aside: {moving}")))?;
            Kept::default()
        }
        Err(error) => return Err(error),
    };
    kept.since.get_or_insert(this_process().0);
    let key = &this_process().1;
    let ended: Vec<String> = kept
        .running
        .iter()
        .filter(|(other, running)| *other != key && now.duration_since(running.written) > ENDED_AFTER)
        .map(|(other, _)| other.clone())
        .collect();
    for other in ended {
        if let Some(running) = kept.running.remove(&other) {
            kept.ended.add(&running.counts);
        }
    }
    let readings = fastctx_platform::readings::snapshot();
    let lagging_libraries = fastctx_platform::readings::gauge(fastctx_types::checks::LAGGING_LIBRARIES).get() as u64;
    kept.running.insert(key.clone(), Running { written: now, counts: Counts::of(&readings), lagging_libraries });
    let mut measured = MEASURED.lock();
    days::add(&mut kept.days, measured.as_ref(), &readings, &days::today());
    kept.bounds_us.clone_from(&readings.bounds_us);
    let bytes = serde_json::to_vec(&kept).map_err(std::io::Error::other)?;
    fastctx_platform::publish(&world.join(FILE), &bytes, Permissions::Private)?;
    // Only what was written down is taken as measured: a write that failed
    // leaves its gains to the next one.
    *measured = Some(readings);
    Ok(())
}

/// Writes this process's counts down as it ends, if they can be at once:
/// what came in its last seconds is not lost to an orderly end.
pub(crate) fn flush() {
    if let Some(world) = WORLD.get() {
        let _ = write(world);
    }
}

/// Begins writing this process's counts down, from now until it ends.
pub(crate) fn start(node: &Arc<Node>) {
    this_process();
    let _ = WORLD.set(node.world.path().to_path_buf());
    let node = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            loop {
                {
                    let Some(node) = node.upgrade() else { return };
                    if let Some(assets) = &node.assets {
                        assets.lag.count();
                    }
                    let world = node.world.path().to_path_buf();
                    let written = fastctx_platform::task::spawn_blocking(move || write(&world)).await;
                    if let Ok(Err(error)) = written {
                        node.log.line(format_args!("the node's checks are not written: {error}"));
                    }
                }
                tokio::select! {
                    () = fastctx_platform::conduct::stirred() => tokio::time::sleep(GATHERED).await,
                    () = tokio::time::sleep(KEPT_EVERY) => {}
                }
            }
        }
    });
}

/// This machine's checks.
fn here(node: &Node) -> Checks {
    let kept = read(node.world.path()).unwrap_or_default();
    let key = &this_process().1;
    let readings = fastctx_platform::readings::snapshot();
    let mut counts = kept.ended.clone();
    for (other, running) in &kept.running {
        if other != key {
            counts.add(&running.counts);
        }
    }
    counts.add(&Counts::of(&readings));
    if let Some(assets) = &node.assets {
        let behind = assets.lag.count();
        if behind > 0 {
            counts.broken.insert(fastctx_types::checks::LAGGING_LIBRARIES.into(), behind);
        }
    }
    let mut held_outside = counts.held_outside;
    held_outside.truncate(LATEST);
    // What this process gained since it last wrote is told with the rest.
    let mut measured_days = kept.days;
    days::add(&mut measured_days, MEASURED.lock().as_ref(), &readings, &days::today());
    let told = measured_days.len().saturating_sub(DAYS);
    measured_days.drain(..told);
    Checks {
        version: env!("CARGO_PKG_VERSION").to_string(),
        started: Some(this_process().0),
        since: kept.since.or(Some(this_process().0)),
        faults: counts.faults,
        broken: counts.broken,
        held_outside,
        held_through: counts.held_through,
        start: crate::start_faults::told(&node.world),
        reconcilers: crate::reconciler::checks(node),
        logins: crate::usage::login_checks(node),
        bounds_us: readings.bounds_us,
        days: measured_days,
    }
}

/// What `checks` tells one who is not this machine's user: which
/// conversations the reconcilers found work of and what the holders of gates said
/// they did are left out, as they may be another account's; the counts stay.
pub(crate) fn for_others(mut checks: Checks) -> Checks {
    for finding in &mut checks.reconcilers.latest {
        finding.conversation.clear();
    }
    for place in &mut checks.held_outside {
        place.doing.clear();
    }
    checks
}

/// This machine's checks, read off the node's own threads.
pub(crate) async fn local(node: &Arc<Node>) -> Result<Checks, Failure> {
    let node = node.clone();
    fastctx_platform::task::spawn_blocking(move || here(&node)).await.map_err(|error| Failure::new(error.to_string()))
}

/// The checks of `machine`, this one where none is named: asked of another
/// only where its hub carries the question and it says it answers.
pub(crate) async fn query(node: &Arc<Node>, acting: &Acting, machine: Option<Written>) -> Result<Checks, Failure> {
    let Some(target) = machine.filter(|machine| !node.is_here(machine)) else {
        return local(node).await;
    };
    let asked = |error: CallFailure| Failure::new(error.to_string());
    let mut refused = None;
    for (link, account) in node.speakers(acting, &target, Purpose::Hands).map_err(asked)? {
        if !link.view().checks {
            refused =
                Some(Failure::unsupported("this network's hub does not carry a machine's checks; update the hub"));
            continue;
        }
        match crate::facts::declared(node, &link, &target.name, &account).await.map_err(asked)? {
            Ok(RemoteReply::Facts(facts)) if facts.checks => {}
            Ok(RemoteReply::Facts(facts)) => {
                return Err(Failure::unsupported(format!(
                    "{target} runs Fastctx {}, which keeps no checks to tell; update it",
                    facts.version
                )));
            }
            Ok(_) => return Err(Failure::new(format!("{target} answered something other than what it is like"))),
            Err(failure) => return Err(failure),
        }
        return match link.call(&target.name, &account, Purpose::Hands, RemoteCall::Checks).await.map_err(asked)? {
            Ok(RemoteReply::Checks(checks)) => Ok(*checks),
            Ok(_) => Err(Failure::new(format!("{target} answered something other than its checks"))),
            Err(failure) => Err(failure),
        };
    }
    Err(refused.unwrap_or_else(|| Failure::new(format!("no account here may work on {target}"))))
}
