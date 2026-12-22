//! Refresh Claude Code's model capabilities independently of the login
//! projection. Readers use the last matching result and never start a CLI.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fastctx_hosts::claude::discovery::{self, Catalog, Settings};
use fastctx_hosts::inventory::walk;
use fastctx_install::apply::Host;
use fastctx_platform::{disk, sync::Mutex, task};
use fastctx_types::agents::Integration;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::models::{DiscoveryIssue, ModelDiscovery};
use jiff::Timestamp;

use super::{Context, kept::FileStamp, workbench};
use crate::{Node, passes};

const PASS: passes::Pass = passes::Pass {
    name: "logins/claude-models",
    within: Duration::from_secs(60),
    rests: Some(Duration::from_secs(300)),
    apart: Duration::from_secs(2),
};
const GOOD: Duration = Duration::from_secs(3600);
const RETRY: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(super) struct State {
    // Serial across logins, including a concurrent scan or first open.
    lane: Arc<tokio::sync::Mutex<()>>,
    entries: Mutex<BTreeMap<String, Arc<Entry>>>,
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    program: PathBuf,
    binary: FileStamp,
    identity: Option<(u64, u64)>,
    settings: Option<FileStamp>,
}

impl Stamp {
    fn read(dir: &Path) -> Option<Self> {
        let program = discovery::executable(crate::claude::program()?);
        Some(Self {
            binary: FileStamp::of(&program)?,
            identity: disk::identity(&program).ok(),
            program,
            settings: FileStamp::of(&dir.join("settings.json")),
        })
    }
}

struct Entry {
    stamp: Stamp,
    catalog: Option<Arc<Catalog>>,
    next: Instant,
    last_success: Option<Timestamp>,
    issue: Option<DiscoveryIssue>,
}

fn entry(node: &Node, dir: &Path, stamp: &Stamp) -> Option<Arc<Entry>> {
    let key = walk::key(dir);
    node.logins.claude_catalog.entries.lock().get(&key).filter(|x| &x.stamp == stamp).cloned()
}

pub(super) fn current(node: &Node, dir: &Path) -> Option<Arc<Catalog>> {
    if workbench::known(node, "claude", dir) != Some(true) {
        return None;
    }
    matching(node, dir)?.catalog.clone()
}

fn matching(node: &Node, dir: &Path) -> Option<Arc<Entry>> {
    let stamp = Stamp::read(dir)?;
    let found = entry(node, dir, &stamp);
    if found.as_ref().is_none_or(|e| e.next <= Instant::now()) {
        passes::ask(node, PASS.name);
    }
    found
}

/// The record and its provenance must come from the same probe.
pub(super) fn snapshot(node: &Node, dir: &Path) -> (Option<Arc<Catalog>>, ModelDiscovery) {
    let Some(found) = matching(node, dir) else {
        let issue = Stamp::read(dir).is_none().then_some(DiscoveryIssue::Missing);
        return (None, ModelDiscovery { issue, ..Default::default() });
    };
    (found.catalog.clone(), ModelDiscovery { last_success: found.last_success, issue: found.issue })
}

/// Share the same bounded CLI lane as scans. A user request never scans
/// another directory, resets edits or waits behind a full batch of logins.
pub(super) async fn redetect(node: &Arc<Node>, dir: PathBuf) -> Result<(), Failure> {
    let lane = tokio::time::timeout(Duration::from_secs(6), node.logins.claude_catalog.lane.clone().lock_owned())
        .await
        .map_err(|_| Failure::not_run("Claude model discovery is busy. Try again shortly."))?;
    let owner = node.clone();
    task::spawn_blocking(move || {
        let _lane = lane;
        let context = Context::of(&owner)?;
        let mut batch = Batch { context, answers: Vec::new() };
        if !batch.one(&owner, &dir, true) {
            return Err(Failure::not_run("the Claude login or its workbench changed during model discovery"));
        }
        Ok(())
    })
    .await
    .map_err(|_| Failure::new("Claude model discovery could not finish"))?
}

pub(super) fn forget(node: &Node, dir: &Path) {
    node.logins.claude_catalog.entries.lock().remove(&walk::key(dir));
}

pub(super) fn register(node: &Arc<Node>) {
    passes::register(node, PASS, |node| async move { refresh(&node, false).await });
}

/// A selection can be requested before the first pass. Even a known
/// model may have different limits under the login's current settings.
pub(crate) async fn prepare(node: &Arc<Node>, home: Option<&Path>) {
    let dir = match home {
        Some(dir) => dir.to_owned(),
        None => {
            let Ok(context) = Context::of(node) else { return };
            context.claude_default
        }
    };
    if current(node, &dir).is_some() {
        return;
    }
    let _ = tokio::time::timeout(Duration::from_secs(10), update(node, vec![dir], false)).await;
}

pub(super) async fn refresh(node: &Arc<Node>, force: bool) -> passes::Left {
    let dirs = workbench::claude_dirs(node);
    let keep: std::collections::BTreeSet<_> = dirs.iter().map(|dir| walk::key(dir)).collect();
    node.logins.claude_catalog.entries.lock().retain(|k, _| keep.contains(k));
    if dirs.is_empty() {
        return passes::Left::Nothing;
    }
    update(node, dirs, force).await
}

// Reuse a program's answer only for identical model settings within this
// pass. Login-specific aliases, edits and permission checks stay separate.
type Answer = Result<Arc<Catalog>, std::io::ErrorKind>;

struct Batch {
    context: Context,
    answers: Vec<(Stamp, Settings, Answer)>,
}

impl Batch {
    fn query(&mut self, stamp: &Stamp, dir: &Path) -> Answer {
        let settings = Settings::read(dir, &self.context.env).map_err(|e| e.kind())?;
        if let Some((_, _, result)) = self.answers.iter().find(|(source, options, _)| {
            source.program == stamp.program
                && source.binary == stamp.binary
                && source.identity == stamp.identity
                && options == &settings
        }) {
            return result.clone();
        }
        let result = discovery::read(&stamp.program, &self.context.env, &settings).map(Arc::new).map_err(|e| e.kind());
        if self.answers.len() < 32 {
            self.answers.push((stamp.clone(), settings, result.clone()));
        }
        result
    }

    fn one(&mut self, node: &Node, dir: &Path, force: bool) -> bool {
        if workbench::known(node, "claude", dir) != Some(true) {
            return false;
        }
        let Some(stamp) = Stamp::read(dir) else {
            if node.logins.claude_catalog.entries.lock().remove(&walk::key(dir)).is_some() {
                super::snapshot::ask(node);
            }
            return true;
        };
        let prior = entry(node, dir, &stamp);
        if !force && prior.as_ref().is_some_and(|x| x.next > Instant::now()) {
            return true;
        }
        if !matches!(super::standing(&self.context, Host::Claude, dir), Ok(Integration::In)) {
            return false;
        }
        let result = self.query(&stamp, dir);
        if Stamp::read(dir).as_ref() != Some(&stamp) || workbench::known(node, "claude", dir) != Some(true) {
            passes::ask(node, PASS.name);
            return false;
        }
        let (catalog, after, last_success, issue) = match result {
            Ok(catalog) => (Some(catalog), GOOD, Some(Timestamp::now()), None),
            Err(kind) => {
                use std::io::ErrorKind;
                node.log.line(format_args!("Claude model discovery unavailable ({kind:?})"));
                let issue = match kind {
                    ErrorKind::TimedOut => DiscoveryIssue::Timeout,
                    ErrorKind::Unsupported => DiscoveryIssue::Unsupported,
                    ErrorKind::InvalidData | ErrorKind::InvalidInput => DiscoveryIssue::Invalid,
                    ErrorKind::NotFound => DiscoveryIssue::Missing,
                    ErrorKind::PermissionDenied => DiscoveryIssue::Denied,
                    _ => DiscoveryIssue::Unavailable,
                };
                (prior.as_ref().and_then(|e| e.catalog.clone()), RETRY, prior.and_then(|e| e.last_success), Some(issue))
            }
        };
        let next = Arc::new(Entry { stamp, catalog, next: Instant::now() + after, last_success, issue });
        let old = node.logins.claude_catalog.entries.lock().insert(walk::key(dir), next.clone());
        if old.as_ref().is_none_or(|old| {
            old.stamp != next.stamp
                || old.last_success != next.last_success
                || old.issue != next.issue
                || old.catalog != next.catalog
        }) {
            super::snapshot::ask(node);
        }
        true
    }
}

async fn update(node: &Arc<Node>, dirs: Vec<PathBuf>, force: bool) -> passes::Left {
    let reading = node.clone();
    let Ok(Ok(context)) = task::spawn_blocking(move || Context::of(&reading)).await else {
        return passes::Left::Work;
    };
    let mut batch = Batch { context, answers: Vec::new() };
    let began = Instant::now();
    for dir in dirs {
        if began.elapsed() >= Duration::from_secs(20) {
            passes::ask(node, PASS.name);
            break;
        }
        // Release the lane between logins. A cold start need not wait
        // behind the rest of a scan. The child owns the permit until exit.
        let lane = node.logins.claude_catalog.lane.clone().lock_owned().await;
        let held = node.clone();
        let done = task::spawn_blocking(move || {
            let _lane = lane;
            batch.one(&held, &dir, force);
            batch
        })
        .await;
        match done {
            Ok(returned) => batch = returned,
            Err(_) => return passes::Left::Work,
        }
    }
    passes::Left::Nothing
}
