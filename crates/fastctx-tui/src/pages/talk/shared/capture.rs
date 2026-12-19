//! Resolve the terminal's character handles against a matching native
//! revision. A send consumes only those identities and the files selected
//! at Enter. Edits arriving later stay in the shared document.

use super::{Base, Going, SendFailure, mutation};
use fastctx_client::{
    World,
    composer::{documents::Documents, watch_id},
};
use fastctx_draft::Document;
use fastctx_types::{
    NoticeId, ResidentId,
    access::Written,
    composer::{
        Change, Composer, MAX_DOCUMENT_CHARACTERS, Request, Target, Updated,
        sync::{self, Bytes, Frame},
    },
};
use std::{collections::HashSet, time::Duration};

fn unsent(error: impl std::fmt::Display) -> SendFailure {
    SendFailure::Unsent(error.to_string())
}

fn uncertain(error: impl std::fmt::Display) -> SendFailure {
    SendFailure::Unconfirmed(error.to_string())
}

pub(super) async fn send(
    world: &World,
    resident: ResidentId,
    machine: Written,
    mut base: Base,
    mut going: Going,
) -> Result<(String, Box<Updated>), SendFailure> {
    let target = Some(machine);
    let mut current = None;
    if going.text.chars().count() > MAX_DOCUMENT_CHARACTERS {
        let (caption, uploaded) = world
            .attach_long_text(resident.clone(), target.clone(), base.epoch, &going.text)
            .await
            .map_err(|e| SendFailure::Unwritten(e.to_string()))?;
        let updated = uploaded.updated.map_err(|e| SendFailure::Unwritten(e.message))?;
        going.files.push(uploaded.attachment.id);
        going.text = caption.to_owned();
        current = Some(updated.composer);
    }
    if let Some(change) = base.edit(Target::Draft, &going.text) {
        let edit = mutation(change).map_err(SendFailure::Unwritten)?;
        base.apply(&edit, &going.text);
        let updated = world
            .update_composer(resident.clone(), target.clone(), edit)
            .await
            .map_err(|error| SendFailure::Unwritten(error.to_string()))?;
        current = Some(updated.composer);
    }

    let (mut stream, change) = prepare(world, &resident, &target, &base, current, going.files).await?;
    let send = mutation(change).map_err(unsent)?;
    if matches!(send.change, Change::SendDocument { take: None, .. }) {
        let reply = world
            .update_composer(resident, target, send)
            .await
            .map_err(|e| if e.is_unconfirmed() { uncertain(e) } else { unsent(e) })?;
        return Ok((going.text, Box::new(reply)));
    }
    let id = send.operation.clone();
    let input = stream.input().ok_or_else(|| unsent("the composer connection closed before sending"))?;
    input.send(sync::Input::Mutate { number: 1, mutation: Box::new(send) }).map_err(unsent)?;
    let receipt =
        tokio::time::timeout(Duration::from_secs(125), outcome(&mut stream, &id)).await.map_err(uncertain)??;
    let mut updated = world.composer(resident, target, Request::Read).await.map_err(uncertain)?;
    updated.delivery = receipt.delivery;
    updated.landed = receipt.landed;
    Ok((going.text, Box::new(updated)))
}

async fn prepare(
    world: &World,
    resident: &ResidentId,
    target: &Option<Written>,
    base: &Base,
    mut current: Option<Composer>,
    files: Vec<NoticeId>,
) -> Result<(Documents, Change), SendFailure> {
    for _ in 0..3 {
        let subscription = sync::Subscription { version: sync::VERSION, known: Vec::new() };
        let mut stream = world
            .watch_documents(resident.clone(), target.clone(), watch_id().map_err(unsent)?, subscription)
            .await
            .map_err(unsent)?;
        let frame =
            tokio::time::timeout(Duration::from_secs(30), stream.next()).await.map_err(unsent)?.map_err(unsent)?;
        let Some(Frame::State { state, documents, mutations, version: sync::VERSION, .. }) = frame else {
            return Err(unsent("the composer did not return its document"));
        };
        if state.draft.epoch != base.epoch {
            return Err(unsent("this draft was already sent"));
        }
        let view = match current.take() {
            Some(view) if view.revision == state.revision => view,
            _ => world.composer(resident.clone(), target.clone(), Request::Read).await.map_err(unsent)?.composer,
        };
        if view.revision != state.revision {
            current = Some(view);
            continue;
        }
        let document = state.draft.id.clone();
        let update = documents
            .into_iter()
            .find(|d| d.document == document)
            .ok_or_else(|| unsent("the draft is no longer available"))?;
        let mut native = Document::restore(&update.update.0).map_err(unsent)?;
        let characters = native.characters();
        if view.draft.epoch != base.epoch
            || view.draft.characters.len() != characters.len()
            || view.draft.characters.iter().zip(&characters).any(|(a, b)| a.text != b.text)
        {
            return Err(unsent("the shared draft changed during synchronization"));
        }
        let selected: HashSet<_> = base.characters.iter().collect();
        let compact = mutations && stream.input().is_some();
        // Current hosts accept a small plain snapshot and a delete-only update.
        // Older hosts derive the deletion from the original visible identities.
        let remove: Vec<_> = view
            .draft
            .characters
            .iter()
            .zip(characters)
            .filter_map(|(a, b)| (selected.contains(&a.id) == compact).then_some(b.id))
            .collect();
        let deletion = native.edit(None, &remove, "").map_err(unsent)?.update;
        let (snapshot, take) = if compact {
            (Document::new().splice(0, 0, &base.text).map_err(unsent)?, Some(Bytes(deletion)))
        } else {
            if native.text() != base.text {
                return Err(unsent("the draft changed on another device before sending"));
            }
            (native.checkpoint(), None)
        };
        let change = Change::SendDocument {
            document,
            epoch: Some(base.epoch),
            snapshot: Bytes(snapshot),
            take,
            attachments: files,
        };
        return Ok((stream, change));
    }
    Err(unsent("the shared draft is changing on another device; send again when it has synced"))
}

async fn outcome(stream: &mut Documents, id: &str) -> Result<sync::Operation, SendFailure> {
    while let Some(frame) = stream.next().await.map_err(uncertain)? {
        let result = match frame {
            Frame::Result { operation, .. } if operation.operation == id => Some(operation),
            Frame::State { state, .. } => state.operations.into_iter().find(|op| op.operation == id),
            Frame::Refused { number: 1, failure } => {
                return Err(if failure.is_unanswered() || failure.is_accepted() {
                    uncertain(failure)
                } else {
                    unsent(failure)
                });
            }
            _ => None,
        };
        if let Some(op) = result
            && !op.accepted
        {
            if let Some(error) = op.failure {
                return Err(unsent(error));
            }
            return Ok(op);
        }
    }
    Err(uncertain("the composer connection closed before confirmation"))
}
