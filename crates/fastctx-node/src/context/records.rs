//! SQL is the context truth. The bounded files are a compatibility projection
//! for running Claude plugins, which continue to pair transient bodies by hash.

use super::storage::{Block, State};
use crate::records as families;
use fastctx_types::{
    ResidentId,
    layout::{ConversationDir, WorldDir},
};
use std::{collections::BTreeMap, io, sync::LazyLock};

pub(crate) const SCHEMA: &str = super::archived::SCHEMA;
pub(super) const BLOCKS: &str = "context-blocks";
pub(super) const STATE: &str = "context-state";

pub(crate) fn prepare(world: &WorldDir, id: &ResidentId) -> io::Result<ConversationDir> {
    let directory = world.conversation(id);
    let folder = super::storage::directory(world, id);
    families::ensure_each(&directory, BLOCKS, move |push| {
        for path in crate::retention::entries(&folder)? {
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|name| name.to_str()).filter(|name| super::storage::valid(name))
            else {
                continue;
            };
            crate::record_migration::file(&path, push, |push| {
                let bytes = fastctx_platform::disk::read(&path)?;
                let mut row: Block = serde_json::from_slice(&bytes)?;
                if row.transient {
                    row.text.clear();
                    row.fact.clear();
                }
                push(families::Source::new(name.into(), path.clone(), families::legacy::raw::merge(&bytes, &row)?)?)
            })?;
        }
        Ok(())
    })?;
    families::ensure_file(&directory, STATE, super::storage::state_path(world, id), |path, push| {
        match fastctx_platform::disk::read(path) {
            Ok(bytes) => {
                let _: State = serde_json::from_slice(&bytes)?;
                push(families::Source::new("current".into(), path.to_path_buf(), bytes)?)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    })?;
    let (projecting, waking) = (directory.clone(), world.clone());
    families::ensure_step(&directory, "context-archive-projection", move || {
        families::write_at(&projecting, fastctx_storage::Priority::Background, 1024, |rows| {
            for (name, block) in blocks(rows)? {
                if block.transient {
                    super::archived::mark(rows, &name)?;
                }
            }
            rows.connection().execute(
                "INSERT OR IGNORE INTO context_projection_dirty(conversation) VALUES(?1)",
                [rows.conversation()],
            )?;
            Ok(())
        })?;
        notify(&waking);
        Ok(())
    })?;
    Ok(directory)
}

pub(super) fn blocks(rows: &families::Rows<'_>) -> fastctx_storage::Result<BTreeMap<String, Block>> {
    let mut query=rows.connection().prepare_cached("SELECT identity,body FROM conversation_records WHERE conversation=?1 AND family='context-blocks' ORDER BY identity LIMIT 13")?;
    let result = query
        .query_map([rows.conversation()], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)))?
        .map(|row| {
            let (key, body) = row?;
            Ok((key, families::decode(&body)?))
        })
        .collect::<fastctx_storage::Result<BTreeMap<_, _>>>()?;
    if result.len() > 12 {
        return Err(fastctx_storage::Error::new(super::words::TOO_MANY));
    }
    Ok(result)
}
fn snapshot(directory: &ConversationDir) -> io::Result<(State, BTreeMap<String, Block>)> {
    families::read(directory, |rows| Ok((rows.get(STATE, "current")?.unwrap_or_default(), blocks(rows)?)))
}

pub(super) fn read<T>(
    world: &WorldDir,
    id: &ResidentId,
    action: impl FnOnce(State, BTreeMap<String, Block>) -> io::Result<T>,
) -> io::Result<T> {
    let directory = prepare(world, id)?;
    let (state, blocks) = snapshot(&directory)?;
    action(state, blocks)
}

pub(super) fn commit<T: Send + 'static>(
    world: &WorldDir,
    id: &ResidentId,
    bytes: usize,
    selection: super::projection::Selection,
    after: impl FnOnce(&T),
    action: impl FnOnce(&families::Rows<'_>) -> fastctx_storage::Result<T> + Send + 'static,
) -> io::Result<T> {
    let directory = prepare(world, id)?;
    crate::conversation_store::with_live_files(&directory, || {
        let (result, dirty, recovering) =
            families::write_at(&directory, fastctx_storage::Priority::Interactive, bytes, move |rows| {
                let recovering = rows.connection().query_row(
                    "SELECT EXISTS(SELECT 1 FROM context_projection_dirty WHERE conversation=?1)",
                    [rows.conversation()],
                    |row| row.get::<_, bool>(0),
                )?;
                let before = rows.connection().total_changes();
                let result = action(rows)?;
                // Decide on the writer: a preceding write may still commit after
                // its caller timed out. An unchanged record leaves no dirty pages.
                let changed = rows.connection().total_changes() != before;
                if changed {
                    rows.connection().execute(
                        "INSERT OR IGNORE INTO context_projection_dirty(conversation) VALUES(?1)",
                        [rows.conversation()],
                    )?;
                }
                Ok((result, changed || recovering, recovering))
            })?;
        after(&result);
        let selection = if recovering { super::projection::Selection::All } else { selection };
        if dirty && super::projection::project(world, id, &directory, selection).is_err() {
            notify(world);
        }
        Ok(result)
    })
}

pub(super) fn state<T: Send + 'static>(
    world: &WorldDir,
    id: &ResidentId,
    action: impl FnOnce(&families::Rows<'_>, &mut State) -> fastctx_storage::Result<T> + Send + 'static,
) -> io::Result<T> {
    commit(
        world,
        id,
        4096,
        super::projection::Selection::State,
        |_| {},
        move |rows| {
            let mut state = rows.get(STATE, "current")?.unwrap_or_default();
            let result = action(rows, &mut state)?;
            rows.put(STATE, "current", &state)?;
            Ok(result)
        },
    )
}

fn project(world: &WorldDir, id: &ResidentId, directory: &ConversationDir) -> io::Result<()> {
    crate::conversation_store::with_live_files(directory, || {
        super::projection::project(world, id, directory, super::projection::Selection::All)
    })
}

pub(super) fn initialized(world: &WorldDir, id: &ResidentId) -> io::Result<bool> {
    let directory = prepare(world, id)?;
    families::read(&directory, |rows| Ok(rows.get::<State>(STATE, "current")?.is_some()))
}

static SIGNALS: LazyLock<
    fastctx_platform::sync::Mutex<std::collections::HashMap<std::path::PathBuf, std::sync::Weak<tokio::sync::Notify>>>,
> = LazyLock::new(Default::default);
fn notify(world: &WorldDir) {
    if let Some(signal) = SIGNALS.lock().get(world.path()).and_then(std::sync::Weak::upgrade) {
        signal.notify_one();
    }
}
/// Pairing needs a readable projection before handing a pointer to the plugin.
pub(super) fn repair(world: &WorldDir, id: &ResidentId) -> io::Result<()> {
    let directory = prepare(world, id)?;
    project(world, id, &directory)
}
pub(super) fn start(node: &std::sync::Arc<crate::Node>) {
    let signal = std::sync::Arc::new(tokio::sync::Notify::new());
    {
        let mut signals = SIGNALS.lock();
        signals.retain(|_, signal| signal.upgrade().is_some());
        signals.insert(node.world.path().to_path_buf(), std::sync::Arc::downgrade(&signal));
    }
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (signal, node) = (signal.clone(), node.clone());
        async move {
            // A repair that keeps failing is tried again later each time, and
            // told when it starts failing or fails otherwise (`crate::said`).
            let mut again = crate::again::Again::default();
            loop {
                let notified = signal.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                let working = node.clone();
                let result=fastctx_platform::task::spawn_blocking(move ||->io::Result<bool> {
                    let mut after=String::new();let mut failed=false;
                    loop {
                        let keys=working.database.read_now(|db| {
                            let mut query=db.prepare_cached("SELECT conversation FROM context_projection_dirty WHERE conversation>?1 ORDER BY conversation LIMIT 16")?;
                            Ok(query.query_map([&after],|row|row.get::<_,String>(0))?.collect::<std::result::Result<Vec<_>,_>>()?)
                        }).map_err(io::Error::other)?;
                        let Some(last)=keys.last() else {break};after=last.clone();
                        for key in keys {
                            let Ok(id) = key.parse::<ResidentId>() else {
                                // Names no conversation, so nothing can repair it.
                                working.log.line(format_args!("letting go of a context projection mark that names no conversation: {key}"));
                                working.database.write_now(128, move |db| {
                                    db.execute("DELETE FROM context_projection_dirty WHERE conversation=?1", [&key])?;
                                    Ok(())
                                }).map_err(io::Error::other)?;
                                continue;
                            };
                            let failure = repair(&working.world, &id).err().map(|error| error.to_string());
                            failed |= failure.is_some();
                            if working.said.changed(&id, "context projection", failure.as_deref()) {
                                working.log.line(format_args!("repairing context projection for {key}: {}", failure.unwrap_or_default()));
                            }
                        }
                    }
                    Ok(failed)
                }).await;
                let failed = match result {
                    Ok(Ok(failed)) => failed,
                    Ok(Err(error)) => {
                        node.log.line(format_args!("reading context projections to repair: {error}"));
                        true
                    }
                    Err(error) => {
                        node.log.line(format_args!("context projection repair worker failed: {error}"));
                        true
                    }
                };
                if failed {
                    tokio::select! {()=&mut notified=>{},()=tokio::time::sleep(again.next())=>{}}
                } else {
                    again.reset();
                    notified.await;
                }
            }
        }
    });
}
