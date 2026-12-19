//! Current disk usage, attributed to conversations that actually exist.
//! Scan the Fastctx tree once. The resident index determines what can be
//! listed, while unrelated bytes still contribute to the physical total.

use super::{
    recordings::{Index, Recording},
    scratch,
};
use crate::{
    Node,
    admission::seen::{self, Looker},
    residents::OnRecord,
};
use fastctx_platform::{disk_usage, sync::Mutex};
use fastctx_types::{
    ResidentId,
    access::Acting,
    data::{ConversationSpace, DataReply, Group, HostRecord, Kinds, LocalSpace, Parts, Space, Unread},
    ipc::Failure,
    layout::Kind,
    residents::{Activity, Origin},
};
use jiff::Timestamp;
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

type Reading = tokio::sync::OnceCell<Result<Space, String>>;

/// Concurrent viewers share only a measurement that is in progress.
/// No old title or access decision survives between inventory requests.
#[derive(Default)]
pub(crate) struct Inventory(Mutex<Weak<Reading>>);

impl Inventory {
    fn current(&self) -> Arc<Reading> {
        let mut request = self.0.lock();
        if let Some(started) = request.upgrade()
            && !started.initialized()
        {
            return started;
        }
        let next = Arc::new(Reading::new());
        *request = Arc::downgrade(&next);
        next
    }
}

pub(super) async fn inspect(node: &Arc<Node>) -> Result<DataReply, Failure> {
    let request = node.inventory.current();
    let checking = node.clone();
    let result = request
        .get_or_init(|| async move {
            fastctx_platform::task::blocking(move || measure(&checking)).await.map_err(|e| e.to_string())
        })
        .await;
    let space = result.as_ref().map_err(|error| Failure::new(error.clone()))?;
    Ok(DataReply::Listed(Box::new(space.clone())))
}

#[derive(Default)]
struct Folder {
    records: u64,
    output: u64,
    scratch: scratch::Contents,
}

#[derive(Default)]
struct Usage {
    rooms: BTreeMap<String, Folder>,
    kinds: Kinds,
    local: LocalSpace,
    root: u64,
    unread: disk_usage::Unread,
}

impl Usage {
    fn count(&mut self, node: &Node, path: &Path, meta: &std::fs::Metadata, bytes: u64) {
        self.root += bytes;
        let Ok(relative) = path.strip_prefix(&node.root) else {
            self.kinds.other += bytes;
            return;
        };
        if relative.starts_with("cache") {
            self.kinds.cache += bytes;
        } else if ["bin", "renewal", "world/bin", "world/claude-plugins"].iter().any(|p| relative.starts_with(p)) {
            self.kinds.program += bytes;
        } else if let Ok(under) = relative.strip_prefix("world/conversations") {
            let mut parts = under.iter();
            let Some(name) = parts.next().and_then(|s| s.to_str()) else {
                self.kinds.conversations += bytes;
                return;
            };
            let room = self.rooms.entry(name.to_string()).or_default();
            match parts.next().and_then(|s| s.to_str()) {
                Some("scratch") => {
                    room.scratch.include(path, meta, bytes);
                    self.local.scratch += bytes;
                    self.kinds.command_output += bytes;
                }
                Some("jobs" | "out" | "artifacts-delivered.json") => {
                    room.output += bytes;
                    self.kinds.command_output += bytes;
                }
                _ => {
                    room.records += bytes;
                    self.kinds.conversations += bytes;
                }
            }
        } else if relative.starts_with("world/assets/originals") {
            self.local.originals += bytes;
            self.kinds.conversations += bytes;
        } else if relative.starts_with("world/assets")
            || (path.parent() == Some(node.world.path())
                && path.file_name().and_then(|f| f.to_str()).is_some_and(|f| f.contains(".sqlite3")))
        {
            self.local.library += bytes;
            self.kinds.conversations += bytes;
        } else {
            self.kinds.other += bytes;
        }
    }

    fn issue(&mut self, what: &str, error: &io::Error) {
        if self.local.issues.len() < 8 {
            self.local.issues.push(format!("{what}: {error}"));
        }
    }
}

fn visible(node: &Node, id: &ResidentId) -> bool {
    !node.residents.is_deleting(id) && seen::resident(node, Looker::Here(&Acting::Here), id)
}

fn title(r: &OnRecord) -> String {
    let first = r.now.as_ref().and_then(|n| n.first_words.as_deref());
    let named = match &r.about.origin {
        Origin::User => r.now.as_ref().and_then(|n| n.title.as_deref()),
        Origin::Colleague { label, .. } => Some(label.as_str()),
    };
    fastctx_client::history_index::title(named, first, r.id.as_str())
}

fn held(node: &Node, r: &OnRecord, working: bool) -> Option<String> {
    if let Some(why) = node.risk.keeps(&node.residents, &r.id) {
        return Some(why);
    }
    if working || r.now.as_ref().is_some_and(|n| n.activity == Activity::Busy || n.turn.is_some()) {
        return Some("it is working; stop it first".into());
    }
    if r.here && !r.about.world_managed() {
        return Some(format!("it is open in {}; close it there first", r.about.host.agent));
    }
    None
}

fn host_record(
    root: &Path,
    record: Recording,
    paths: &mut HashSet<PathBuf>,
    files: &mut disk_usage::FileSet,
    usage: &mut Usage,
) -> HostRecord {
    if record.sessions.is_empty() {
        return HostRecord::None;
    }
    let mut bytes = 0;
    for file in record.files {
        if !paths.insert(file.clone()) {
            continue;
        }
        let mut measured = 0;
        match files.visit(&file, |_, _, bytes| measured += bytes) {
            Ok(unread) => usage.unread.add(unread),
            Err(error) => {
                usage.issue(&file.to_string_lossy(), &error);
                continue;
            }
        }
        bytes += measured;
        if !file.starts_with(root) {
            usage.kinds.host_records += measured
        }
    }
    if record.transcript { HostRecord::Kept { bytes, days: record.days } } else { HostRecord::Missing { bytes } }
}

fn measure(node: &Arc<Node>) -> io::Result<Space> {
    let mut usage = Usage::default();
    let mut external = HashSet::new();
    let mut files = disk_usage::FileSet::default();
    let mut index = Index::inventory();
    usage.unread = files.visit(&node.root, |path, meta, bytes| usage.count(node, path, meta, bytes))?;
    let mut running = HashSet::new();
    let rooms = node.world.conversations();
    match crate::job_index::running(&node.world) {
        Ok(jobs) => {
            for (_, path) in jobs {
                if let Some(name) = path.strip_prefix(&rooms).ok().and_then(|p| p.iter().next()?.to_str()) {
                    running.insert(name.to_string());
                }
            }
        }
        Err(e) => usage.issue("active commands", &e),
    }
    let mut conversations = Vec::new();
    let mut titles = BTreeMap::new();
    let mut busy = HashSet::new();
    for r in node.residents.everyone() {
        if !visible(node, &r.id) {
            continue;
        }
        let name = r.id.to_string();
        let title = title(&r);
        let held = held(node, &r, running.contains(&name));
        if held.is_some() {
            busy.insert(name.clone());
        }
        let host = index
            .locate(node, &r.id, Some(&r.about))
            .map(|record| host_record(&node.root, record, &mut external, &mut files, &mut usage))
            .unwrap_or_else(|e| {
                usage.issue(&name, &e);
                HostRecord::Missing { bytes: 0 }
            });
        let location = usage.rooms.get(&name);
        let records = location.map_or(0, |f| f.records);
        let command_output = location.map_or(0, |f| f.output + f.scratch.bytes);
        let bytes = records + command_output + host.bytes();
        if !visible(node, &r.id) {
            continue;
        }
        titles.insert(name.clone(), title.clone());
        conversations.push(ConversationSpace {
            name,
            agent: r.about.host.agent,
            title: Some(title),
            town: r.town,
            group: if r.removed.is_some() { Group::Removed } else { Group::Listed },
            lives_on: Some(node.machine()),
            last_activity: Some(r.now.map_or(r.about.born_at, |n| n.since.max(n.last_tool_at.unwrap_or(n.since)))),
            bytes,
            parts: Parts { records, command_output, host },
            unopened: false,
            held,
        });
    }
    for (name, folder) in usage.rooms {
        let Some(kind) = Kind::of(&name) else { continue };
        let guest = matches!(kind, Kind::Guest(_) | Kind::Visiting { .. });
        let title = if guest {
            kind.resident().to_string()
        } else if let Some(title) = titles.get(&name) {
            title.clone()
        } else {
            continue;
        };
        let working = running.contains(&name) || busy.contains(&name);
        if let Some(room) = folder.scratch.describe(name, title, guest, working) {
            usage.local.rooms.push(room);
        }
    }
    let mut unread = usage.unread;
    if let Some(missed) = index.catalog.unread {
        unread.add(missed);
    }
    usage.local.rooms.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    usage.local.guest_days = Some(crate::retention::guest_days(&node.world)?);
    usage.local.available = fastctx_platform::space::available(&node.root).ok();
    conversations.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    Ok(Space {
        machine: node.machine(),
        at: Timestamp::now(),
        root: crate::world::native(&node.root),
        root_bytes: usage.root,
        local: Some(usage.local),
        kinds: usage.kinds,
        conversations,
        output_days: crate::retention::days(&node.world)?,
        output_retention: None,
        claude_logins: index.logins.into_values().collect(),
        unread: (unread.entries != 0).then_some(Unread { entries: unread.entries, first: unread.first }),
    })
}
