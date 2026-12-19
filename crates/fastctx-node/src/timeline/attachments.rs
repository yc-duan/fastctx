//! Conversation history carries descriptions. Only an explicit read reaches
//! the storage computer. A legacy object stays referenced until the original
//! has been verified independently.

use super::assets::placed;
use crate::Node;
use fastctx_content::v2::{ConversationAttachment, Kind as _, Write, Writer};
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use fastctx_types::attachments::Attachment;
use fastctx_types::ipc::Failure;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

/// How many times an attachment was placed in each conversation since this
/// node began.
static PLACED: LazyLock<Mutex<HashMap<ResidentId, u64>>> = LazyLock::new(Mutex::default);

/// The conversations whose attachments were looked at whole since this node
/// began: as many placed as then, in which holding period. One placed
/// meanwhile, or a period held anew, is looked at again (MM16, K15).
static LOOKED: LazyLock<Mutex<HashMap<ResidentId, (u64, i64)>>> = LazyLock::new(Mutex::default);

/// The most attachments one commit writes.
const AT_ONCE: usize = 64;

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

/// An attachment was placed in `resident`'s directory: looked at again.
pub(crate) fn placed_here(node: &Node, resident: &ResidentId) {
    *PLACED.lock().entry(resident.clone()).or_default() += 1;
    super::tail::wanted(node, resident);
}

type Found = (String, Attachment);

/// Include inherited references and receipts predating the index.
fn kept(room: &fastctx_types::layout::ConversationDir) -> std::io::Result<(Vec<Found>, bool)> {
    let directory = room.attachments();
    let mut found = Vec::new();
    let mut unread = false;
    let entries = match fastctx_platform::disk::read_dir(&directory) {
        Ok(entries) => Some(entries),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    for entry in entries.into_iter().flatten() {
        let entry = entry?;
        let folder = entry.path();
        let Some(slot) = folder.file_name().and_then(|name| name.to_str()).map(str::to_string) else { continue };
        let bytes = match fastctx_platform::disk::read(folder.join("receipt.json")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                unread = true;
                continue;
            }
            Err(_) => match fastctx_platform::disk::read(folder.join("reference.json")) {
                Ok(bytes) => bytes,
                Err(error) => {
                    unread |= error.kind() != std::io::ErrorKind::NotFound;
                    continue;
                }
            },
        };
        let Ok(attachment) = serde_json::from_slice::<Attachment>(&bytes) else {
            unread = true;
            continue;
        };
        found.push((slot, attachment));
    }
    let mut known: std::collections::HashSet<String> = found.iter().map(|(slot, _)| slot.clone()).collect();
    for attachment in crate::attachments::index::listed(room)? {
        let slot = attachment.id.to_string();
        if known.insert(slot.clone()) {
            found.push((slot, attachment));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((found, unread))
}

/// Write only missing descriptions or verified legacy replacements.
pub(super) async fn produce(
    node: &Arc<Node>,
    resident: &ResidentId,
    producing: &super::serial::Serial,
) -> Result<usize, Failure> {
    let placed_count = PLACED.lock().get(resident).copied().unwrap_or(0);
    // Held by each piece of blocking work too (LL16).
    let held = producing.hold(resident).await;
    let Some(assets) = node.assets.as_ref() else { return Ok(0) };
    let Some((about, _)) = node.residents.about(resident) else { return Ok(0) };
    let Some(placed) = placed(node, &about)? else { return Ok(0) };
    let room = node.world.conversation(resident);
    let (library, scope) = (assets.library.clone(), placed.scope.clone());
    if crate::assets::release::released_away(room.path(), &scope, &assets.device()) {
        return Ok(0);
    }
    let (asking, looked, holds) = (library.clone(), scope.clone(), held.clone());
    let (holding, live, orderer) = fastctx_platform::task::blocking(move || {
        let _held = holds;
        Ok::<_, fastctx_content::Error>((
            asking.holding(&looked)?,
            asking.is_live(&looked)? && asking.is_pulled(&looked)?,
            asking.orderer(&looked, ConversationAttachment::STREAM)?,
        ))
    })
    .await
    .map_err(failure)?;
    // Not before the scope is held here; for one from elsewhere, not before
    // the hub described it (AG10); ordered elsewhere, taken over first.
    let Some(holding) = holding else { return Ok(0) };
    if LOOKED.lock().get(resident) == Some(&(placed_count, holding)) {
        return Ok(0);
    }
    let born_elsewhere = node.residents.birth_machine(resident).is_some_and(|born| !node.is_me(&born));
    if born_elsewhere && !live {
        return Ok(0);
    }
    if orderer.is_some_and(|orderer| orderer != assets.device()) {
        crate::assets::takeover::want(node, &placed.hub, &scope, ConversationAttachment::STREAM);
        return Ok(0);
    }
    let checking = node.clone();
    let signer = assets.signer();
    let written = fastctx_platform::task::blocking(move || {
        let _held = held;
        let writer = Writer::<ConversationAttachment>::new(&library, &scope, ConversationAttachment::STREAM)
            .map_err(failure)?
            .in_holding(holding);
        let (mut writes, mut written) = (Vec::new(), 0);
        let (found, mut unread) = kept(&room).map_err(failure)?;
        for (slot, attachment) in found {
            let item = slot.into_bytes();
            let mut verified = false;
            if let Some(entry) = library.item(&scope, ConversationAttachment::STREAM, &item).map_err(failure)? {
                if entry.objects.is_empty() || !checking.is_me(&attachment.owner.machine) {
                    continue;
                }
                if let Err(error) = crate::attachments::verified_original(&checking, &attachment, &Default::default()) {
                    // Keep the legacy reference. Transient failures must not
                    // mark the entire scan complete for this holding period.
                    unread |= error.code != Some(fastctx_types::ipc::FailureCode::OriginalGone);
                    continue;
                }
                verified = true;
            }
            let image = attachment.file.media_type.starts_with("image/");
            let body = serde_json::to_vec(&serde_json::json!({
                "id": attachment.id,
                "name": attachment.file.name,
                "media_type": attachment.file.media_type,
                "size": attachment.file.size,
                "sha256": attachment.file.sha256,
                "verified_original":verified,
                "image": image,
                "owner": attachment.owner,
            }))
            .map_err(failure)?;
            writes.push(Write::<ConversationAttachment> {
                order: item.clone(),
                item,
                value: Some(body),
                objects: Vec::new(),
            });
            if writes.len() >= AT_ONCE {
                written += writes.len();
                writer.write_all(std::mem::take(&mut writes), Vec::new(), false, signer.clone()).map_err(failure)?;
            }
        }
        if !writes.is_empty() {
            written += writes.len();
            writer.write_all(writes, Vec::new(), false, signer).map_err(failure)?;
        }
        Ok::<_, Failure>((written, unread))
    })
    .await?;
    let (written, unread) = written;
    // Looked at whole only when everything could be read (L07); what could
    // not be is looked at again soon, the job asked again (M08).
    if unread {
        return Err(failure(format!("{resident}'s attachments: some could not be read now; {written} written")));
    }
    LOOKED.lock().insert(resident.clone(), (placed_count, holding));
    Ok(written)
}
