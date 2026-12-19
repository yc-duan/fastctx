//! Durable composer state. Mutations own their document until commit; errors
//! leave the cell empty so the next caller reconstructs confirmed authority.

use super::*;

pub(super) fn existing<'a>(node: &'a Node, id: &'a ResidentId) -> Future<'a, Option<Cell>> {
    Box::pin(async move {
        if !node.residents.knows(id) {
            return Ok(None);
        }
        if let Some(cell) = node.composers.cells.get(id) {
            return Ok(Some(cell));
        }
        if persistence::exists(node, id).await? {
            return Ok(Some(node.composers.cell(id)));
        }
        let directory = node.world.conversation(id);
        let exists =
            fastctx_platform::task::spawn_blocking(move || fastctx_platform::disk::exists(directory.composer()))
                .await
                .map_err(failure)?
                .map_err(failure)?;
        // Migration can commit and remove the legacy file between the first
        // SQL read and the file probe. Recheck authority before saying absent.
        Ok((exists || persistence::exists(node, id).await?).then(|| node.composers.cell(id)))
    })
}

pub(super) fn load<'a>(node: &'a Arc<Node>, id: &'a ResidentId, cell: &'a mut Option<Stored>) -> Future<'a, ()> {
    Box::pin(async move {
        crate::conversation_store::transfer::wait(node, id).await?;
        let recover = super::recovery::pending(node, id);
        if cell.is_some() && !recover {
            return Ok(());
        }
        if !node.residents.knows(id) {
            return Err(failure("unknown resident"));
        }
        let mut state = match cell.take() {
            Some(state) => state,
            None => persistence::read(node, id).await?,
        };
        let mut changed = false;
        if recover {
            changed |= super::recovery::settle(node, id, &mut state).await?;
            changed |= uploads::recover(node, id, &mut state).await?;
        }
        changed |= state.documents().any(|document| document.metadata_dirty());
        if !state.persisted || changed {
            let prepared = persistence::prepare(id, &mut state)?;
            let compact_due = prepared.compact_due();
            node.database
                .write_at(fastctx_storage::Priority::Interactive, prepared.bytes, move |transaction| {
                    prepared.commit(transaction)
                })
                .await
                .map_err(failure)?;
            if compact_due {
                node.durable_jobs.stir(compaction::KIND);
            }
        }
        // The draft file an older node kept goes once the database holds
        // the draft; where removing it fails, the database is read first.
        forget_file(node, id).await;
        if recover {
            super::recovery::finished(node, id);
        }
        watching::restore(node, id, &mut state);
        failures::apply(node, id, &mut state);
        submissions::restore_stop(node, id, &state);
        let revision = state.revision;
        let busy = super::idle::busy(&state);
        *cell = Some(state);
        let runtime = tokio::runtime::Handle::current();
        if recover {
            publication::settled(node, &runtime, id, revision, busy);
            if watching::legacy(node, id) {
                legacy_refresh::request(node, &runtime, id, revision);
            }
        } else {
            publication::invalidate(node, &runtime, id, revision);
        }
        Ok(())
    })
}

/// Takes away the draft file an older node kept, the database now holding
/// the draft.
pub(super) async fn forget_file(node: &Node, id: &ResidentId) {
    let file = node.world.conversation(id).composer();
    let log = node.log.clone();
    let removed = fastctx_platform::task::spawn_blocking(move || match fastctx_platform::disk::remove_file(&file) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log.line(format_args!("taking away {}: {error}", file.display())),
    })
    .await;
    if let Err(error) = removed {
        node.log.line(format_args!("taking away an imported composer: {error}"));
    }
}

pub(super) fn publish<'a>(
    node: &'a Arc<Node>,
    id: &'a ResidentId,
    cell: &'a mut Option<Stored>,
    next: Stored,
) -> Future<'a, ()> {
    Box::pin(async move { publish_then(node, id, cell, next, || {}).await })
}

pub(super) fn publish_then<'a>(
    node: &'a Arc<Node>,
    id: &'a ResidentId,
    cell: &'a mut Option<Stored>,
    next: Stored,
    committed: impl FnOnce() + Send + 'static,
) -> Future<'a, ()> {
    publish_at(node, id, cell, next, true, committed)
}

/// As `publish_then`, committed without waiting for the disk where not
/// `durable`: words sent are taken so (受理, design §3) — their record
/// in the asset library and its operation are what is waited for
/// (已落盘), and the sender keeps them until then, sending them again
/// under the same operation where this commit was lost.
pub(super) fn publish_at<'a>(
    node: &'a Arc<Node>,
    id: &'a ResidentId,
    cell: &'a mut Option<Stored>,
    mut next: Stored,
    durable: bool,
    committed: impl FnOnce() + Send + 'static,
) -> Future<'a, ()> {
    Box::pin(async move {
        if !node.residents.knows(id) {
            return Err(failure("unknown resident"));
        }
        let mut operations = next.operations();
        super::settling::shown(node, id, &mut operations);
        let prepared = persistence::prepare(id, &mut next)?;
        let compact_due = prepared.compact_due();
        let documents = node.composers.streams.prepare(id, synchronized(&mut next, &prepared, operations)?);
        let view = watching::legacy(node, id).then(|| Arc::new(next.view()));
        let revision = next.revision;
        let busy = super::idle::busy(&next);
        let (weak, published_id, runtime) = (Arc::downgrade(node), id.clone(), tokio::runtime::Handle::current());
        let discarded = !prepared.discarded.is_empty();
        let bytes = prepared.bytes;
        let write = move |transaction: &fastctx_storage::rusqlite::Connection| prepared.commit(transaction);
        let after = move |_: &_| {
            documents.committed();
            if discarded {
                crate::attachments::releases::wake();
            }
            if let Some(node) = weak.upgrade() {
                if compact_due {
                    node.durable_jobs.stir(compaction::KIND);
                }
                match view {
                    Some(view) => publication::committed(&node, &runtime, &published_id, view, busy),
                    None => publication::settled(&node, &runtime, &published_id, revision, busy),
                }
            }
            committed();
        };
        let priority = fastctx_storage::Priority::Interactive;
        let result = if durable {
            node.database.write_then_at(priority, bytes, write, after).await
        } else {
            node.database.write_relaxed_then_at(priority, bytes, write, after).await
        };
        match result {
            Ok(()) => {
                *cell = Some(next);
                Ok(())
            }
            Err(reason) => {
                let error = failures::storage(reason);
                failures::hold(node, id, next.revision, next.held.unwrap_or_else(|| error.message.clone()));
                node.watchers.publish(
                    id,
                    &SessionEvent {
                        at: jiff::Timestamp::now(),
                        happened: Happened::Changed {
                            turn: None,
                            change: SessionChange::ComposerFailed { error: error.message.clone() },
                        },
                    },
                );
                Err(error)
            }
        }
    })
}

fn synchronized(
    state: &mut Stored,
    prepared: &persistence::Prepared,
    operations: Vec<fastctx_types::composer::sync::Operation>,
) -> Result<fastctx_types::composer::sync::Frame, Failure> {
    use fastctx_types::composer::sync::{self, Bytes, Frame, Update};
    let visible = state.visible_document_ids();
    let mut documents = prepared.updates()?;
    documents.retain(|document| visible.contains(&document.document));
    let provided: HashSet<_> = documents.iter().map(|document| document.document.clone()).collect();
    for document in state.documents().filter(|document| {
        visible.contains(&document.id)
            && !state.observed_documents.contains(&document.id)
            && !provided.contains(&document.id)
    }) {
        documents.push(Update {
            document: document.id.clone(),
            revision: document.revision,
            update: Bytes(document.update_for(None)?),
        });
    }
    state.observed_documents = visible;
    let mut metadata = state.metadata();
    metadata.operations = operations;
    Ok(Frame::State {
        version: sync::VERSION,
        state: Box::new(metadata),
        documents,
        vectors: Vec::new(),
        mutations: true,
    })
}

pub(super) fn event(composer: fastctx_types::composer::Composer) -> SessionEvent {
    SessionEvent {
        at: jiff::Timestamp::now(),
        happened: Happened::Changed { turn: None, change: SessionChange::Composer { composer: Box::new(composer) } },
    }
}

/// Marks inputs for lazy recovery after startup has restored host facts.
/// Registering identities does not read or materialize any draft.
pub fn prepare_recovery(node: &Node) {
    let ids: Vec<_> =
        node.residents.everyone().filter(|resident| resident.removed.is_none()).map(|resident| resident.id).collect();
    node.composers.recovering.lock().extend(ids);
}

/// Completes this conversation's old reservation before any inbox batch can
/// reach a host. The caller has not acquired the conversation's action gate.
pub(crate) async fn restore_before_delivery(node: &Arc<Node>, id: &ResidentId) -> Result<bool, Failure> {
    if !super::recovery::pending(node, id) {
        return Ok(false);
    }
    let gate = node.residents.management(id)?;
    let _reading = crate::gate_waits::shared(node, id, &gate).await?;
    node.residents.active(id)?;
    if let Some(cell) = existing(node, id).await? {
        let mut cell = cell.lock().await;
        load(node, id, &mut cell).await?;
    } else {
        super::recovery::finished(node, id);
    }
    Ok(true)
}

pub(super) async fn recover_one(node: &Arc<Node>, resident: &ResidentId) -> Result<(), Failure> {
    let gate = node.residents.management(resident)?;
    let _reading = gate.read().await;
    node.residents.active(resident)?;
    let Some(cell) = existing(node, resident).await? else {
        return Ok(());
    };
    let mut cell = cell.lock().await;
    load(node, resident, &mut cell).await?;
    drop(cell);
    schedule(node, resident);
    Ok(())
}
