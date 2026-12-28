//! One current scratch coordinate per machine, with monotonic delivery receipts.
//! The pending projection is indexed separately, so collecting nothing never
//! scans every machine this conversation has visited.

use crate::records;
use fastctx_types::{
    ResidentId,
    layout::{ConversationDir, WorldDir},
    scratch::Descriptions,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, sync::LazyLock};

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    revision: u64,
    path: Result<String, String>,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Receipt {
    revisions: BTreeMap<String, u64>,
    #[serde(skip)]
    pub(crate) shown: std::ops::Range<usize>,
    #[serde(skip)]
    pub(crate) reserved: bool,
}
static GATES: LazyLock<crate::record_gates::Gates> = LazyLock::new(|| {
    crate::record_gates::Gates::new(fastctx_platform::doing::Rank::RECORDS, "scratch catalog observation")
});

pub(crate) fn prepare(world: &WorldDir, id: &ResidentId) -> io::Result<ConversationDir> {
    let directory = world.conversation(id);
    if fastctx_platform::disk::exists(world.deleted().join(format!("{id}.json")))?
        || fastctx_platform::disk::exists(directory.path().join("deleting"))?
        || !fastctx_platform::disk::exists(directory.path())?
    {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the conversation is unavailable"));
    }
    let path = directory.path().join("scratch-locations.json");
    records::legacy::map_field::<Entry>(&directory, "scratch-known", &path, "known")?;
    records::legacy::map_field::<u64>(&directory, "scratch-seen", &path, "seen")?;
    records::ensure_file(&directory, "scratch-state", path, |path, push| {
        if let Some(described) = records::legacy::field::<bool>(path, "described")? {
            push(records::Source::new("described".into(), path.to_path_buf(), serde_json::to_vec(&described)?)?)?;
        }
        Ok(())
    })?;
    let source = directory.clone();
    records::ensure_step(&directory, "scratch-unseen", move || {
        let directory = source;
        let mut after = String::new();
        loop {
            let page = records::read(&directory, |rows| rows.key_page::<Entry>("scratch-known", &after, 16))?;
            let Some(last) = page.last() else { break };
            after = last.0.clone();
            for (machine, entry) in page {
                let seen = records::read(&directory, |rows| rows.get::<u64>("scratch-seen", &machine))?.unwrap_or(0);
                if seen < entry.revision {
                    let bytes = fastctx_types::json_size(&entry)?;
                    records::write_at(
                        &directory,
                        crate::record_migration::scheduler::priority(),
                        bytes,
                        move |rows| rows.put("scratch-unseen", &machine, &entry),
                    )?;
                }
            }
        }
        Ok(())
    })?;
    Ok(directory)
}

pub(super) fn observe(world: &WorldDir, id: &ResidentId, paths: Descriptions, described: bool) -> io::Result<()> {
    let directory = prepare(world, id)?;
    let gate = GATES.get(directory.path());
    let _observing = gate.lock();
    if described && records::read(&directory, |rows| rows.get::<bool>("scratch-state", "described"))?.unwrap_or(false) {
        return Ok(());
    }
    // A repeated execution normally reports the same one or two
    // locations. No writer is needed when all are already known and seen.
    if !described
        && paths.len() <= 16
        && records::read(&directory, |rows| {
            for (machine, path) in &paths {
                let Some(known) = rows.get::<Entry>("scratch-known", machine)? else { return Ok(false) };
                if known.path != *path || rows.get::<u64>("scratch-seen", machine)?.unwrap_or(0) < known.revision {
                    return Ok(false);
                }
            }
            Ok(true)
        })?
    {
        return Ok(());
    }
    let mut paths = paths.into_iter();
    loop {
        let group: Vec<_> = paths.by_ref().take(16).collect();
        if group.is_empty() {
            break;
        }
        let bytes = fastctx_types::json_size(&group)?;
        records::write_at(&directory, fastctx_storage::Priority::Normal, bytes, move |rows| {
            for (machine, path) in group {
                let prior = rows.get::<Entry>("scratch-known", &machine)?;
                let revision = match prior {
                    Some(entry) if entry.path == path => entry.revision,
                    prior => {
                        let revision = prior.map_or(Ok(1), |entry| {
                            entry
                                .revision
                                .checked_add(1)
                                .ok_or_else(|| fastctx_storage::Error::new("scratch revision exhausted"))
                        })?;
                        rows.put("scratch-known", &machine, &Entry { revision, path: path.clone() })?;
                        revision
                    }
                };
                let seen = rows.get::<u64>("scratch-seen", &machine)?.unwrap_or(0);
                if described {
                    rows.put("scratch-seen", &machine, &seen.max(revision))?;
                    rows.delete("scratch-unseen", &machine)?;
                } else if seen < revision {
                    rows.put("scratch-unseen", &machine, &Entry { revision, path })?;
                }
            }
            Ok(())
        })?;
    }
    if described {
        records::write_at(&directory, fastctx_storage::Priority::Normal, 16, |rows| {
            rows.put("scratch-state", "described", &true)
        })?;
    }
    Ok(())
}
pub(super) fn collect(world: &WorldDir, id: &ResidentId, start: usize) -> io::Result<(Vec<String>, Receipt)> {
    let directory = prepare(world, id)?;
    records::read(&directory, |rows| {
        let mut receipt = Receipt::default();
        let mut notes = Vec::new();
        let mut bytes = 0;
        let mut after = String::new();
        'pages: loop {
            let page = rows.key_page::<Entry>("scratch-unseen", &after, 16)?;
            let Some(last) = page.last() else { break };
            after = last.0.clone();
            for (machine, entry) in page {
                let note = fastctx_types::scratch::words::note(&machine, &entry.path);
                if bytes + note.len() > 32 * 1024 && !notes.is_empty() {
                    break 'pages;
                }
                bytes += note.len();
                notes.push(note);
                receipt.revisions.insert(machine, entry.revision);
            }
        }
        receipt.shown = start..start + notes.len();
        Ok((notes, receipt))
    })
}
pub(super) fn acknowledge(world: &WorldDir, id: &ResidentId, receipt: &Receipt) -> io::Result<()> {
    let directory = prepare(world, id)?;
    let mut revisions = receipt.revisions.iter();
    loop {
        let group: Vec<_> = revisions.by_ref().take(16).map(|(key, value)| (key.clone(), *value)).collect();
        if group.is_empty() {
            break;
        }
        records::write_at(&directory, fastctx_storage::Priority::Interactive, 1024, move |rows| {
            for (machine, revision) in group {
                let seen = rows.get::<u64>("scratch-seen", &machine)?.unwrap_or(0).max(revision);
                rows.put("scratch-seen", &machine, &seen)?;
                if rows.get::<Entry>("scratch-known", &machine)?.is_some_and(|entry| entry.revision <= seen) {
                    rows.delete("scratch-unseen", &machine)?;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
