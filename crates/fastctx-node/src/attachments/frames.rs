//! Preserve only sampled frames, never the input file. Large MCP replies
//! may be recorded by Codex as clipped JSON rather than as image blocks.
//! The ordinary delivery ledger binds one ordered batch to the host call.

use super::*;
use crate::records;
use base64::Engine as _;
use fastctx_types::{
    NoticeId,
    media::Page,
    session::{Content, Fingerprint, Happened, SessionEvent, ToolStatus, What},
};

/// Time belongs to an occurrence, never to the identity of its pixels.
/// A normal delivery reader can still read this list as plain attachments.
#[derive(Serialize, Deserialize)]
struct Sample {
    at_us: u64,
    #[serde(flatten)]
    file: Attachment,
}

struct Batch(NoticeId, Vec<Sample>);

impl Batch {
    fn keep(self, room: &ConversationDir) -> Result<(), Failure> {
        delivered::prepare(room).map_err(failure)?;
        let bytes = fastctx_types::json_size(&self.1).map_err(failure)?;
        records::write_at(room, fastctx_storage::Priority::Normal, bytes, move |rows| {
            rows.put(delivered::FAMILY, self.0.as_str(), &self.1)
        })
        .map_err(failure)
    }
}

fn delivery_id(call: &str) -> Option<NoticeId> {
    if call.is_empty() || call.len() > 8192 {
        return None;
    }
    let hash = format!("{:x}", Sha256::digest(call.as_bytes()));
    NoticeId::try_from(format!("frames-{}", &hash[..48])).ok()
}

/// A media page is indivisible: its cursor can advance only if all of
/// these frames are passed on. Small pages already survive in the item.
pub(crate) async fn retain(node: &Arc<Node>, resident: &ResidentId, call: &str, page: Box<Page>) -> Box<Page> {
    let Some(id) = delivery_id(call) else { return page };
    let size = page.frames.iter().map(|f| f.jpeg.len()).sum::<usize>() + page.wav.as_ref().map_or(0, String::len);
    if page.frames.is_empty() || size < 48 * 1024 {
        return page;
    }
    let place = node.places.using(resident.as_str()).await;
    let (node, resident) = (node.clone(), resident.clone());
    fastctx_platform::task::blocking(move || {
        let _place = place;
        if let Err(error) = save(&node, &resident, id, &page) {
            node.log.line(format_args!("{}'s frame preview was not retained: {}", resident, error.message));
        }
        page
    })
    .await
}

fn save(node: &Node, resident: &ResidentId, id: NoticeId, page: &Page) -> Result<(), Failure> {
    node.residents.active(resident)?;
    let (about, town) = node.residents.about(resident).ok_or_else(Failure::original_gone)?;
    if !about.world_managed() || about.host.agent.as_str() != "codex" {
        return Ok(());
    }
    let room = node.world.conversation(resident);
    if !index::admits_samples(&room, page.frames.len()).map_err(failure)? {
        return Err(failure("not enough free attachment references for frame previews"));
    }
    let mut files: Vec<Sample> = Vec::new();
    for frame in &page.frames {
        let bytes = base64::engine::general_purpose::STANDARD.decode(&frame.jpeg).map_err(failure)?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let at_us = frame.timestamp_us;
        if let Some(same) = files.iter().find(|v| v.file.file.sha256 == hash) {
            let file = same.file.clone();
            files.push(Sample { at_us, file });
            continue;
        }
        let file = UploadFile {
            name: "frame.jpg".into(),
            media_type: "image/jpeg".into(),
            size: bytes.len() as u64,
            sha256: hash.clone(),
        };
        let wanted = Attachment {
            id: NoticeId::try_from(format!("frame-{}", &hash[..48])).map_err(failure)?,
            owner: Address { machine: node.machine(), resident: resident.clone() },
            conversation: None,
            original: None,
            town: town.clone(),
            path: String::new(),
            file,
        };
        let (directory, existing) = slot(&room.attachments(), &wanted)?;
        let receipt = match existing {
            Some(receipt) => receipt,
            None => {
                let mut transfer = arriving_in(&directory, wanted, false)?;
                for chunk in bytes.chunks(UPLOAD_CHUNK) {
                    transfer.write(chunk)?;
                }
                transfer.finish()?
            }
        };
        files.push(Sample { at_us, file: receipt });
    }
    node.residents.active(resident)?;
    Batch(id, files).keep(&room)?;
    crate::timeline::attached(node, resident);
    Ok(())
}

fn item_of(event: &SessionEvent) -> Option<NoticeId> {
    let Happened::Finished { item, .. } = &event.happened else { return None };
    let What::Tool(tool) = &item.what else { return None };
    if tool.server.as_deref() != Some("fastctx")
        || tool.name != fastctx_types::media::TOOL
        || tool.status != ToolStatus::Done
    {
        return None;
    }
    delivery_id(&item.id)
}

fn batch(directory: &ConversationDir, id: NoticeId) -> std::io::Result<Option<Batch>> {
    let images: Option<Vec<Sample>> = records::read(directory, |rows| rows.get(delivered::FAMILY, id.as_str()))?;
    Ok(images.filter(|files| !files.is_empty()).map(|files| Batch(id, files)))
}

/// Fork only calls present in the child returned by the host. The delivery
/// key is unchanged; each distinct original gets its own pin in the child.
pub(crate) fn inherit(node: &Node, parent: &ResidentId, child: &ResidentId, items: Vec<String>) -> Result<(), Failure> {
    let source = node.world.conversation(parent);
    let target = node.world.conversation(child);
    for item in items {
        let Some(id) = delivery_id(&item) else { continue };
        let Some(batch) = batch(&source, id).map_err(failure)? else { continue };
        let mut seen = std::collections::HashSet::new();
        let files: Vec<_> = batch.1.iter().filter(|s| seen.insert(&s.file.id)).map(|s| s.file.clone()).collect();
        references::keep_inherited(node, parent, child, &files)?;
        batch.keep(&target)?;
        crate::timeline::attached(node, child);
    }
    Ok(())
}

pub(crate) fn restore(directory: &ConversationDir, event: &mut SessionEvent) {
    if let Happened::Finished { item, .. } = &event.happened
        && let What::Tool(tool) = &item.what
        && tool.output.iter().any(|p| matches!(p, Content::Image { .. } | Content::ImageRef { .. }))
    {
        return;
    }
    let Some(id) = item_of(event) else { return };
    let Ok(Some(Batch(_, frames))) = batch(directory, id) else { return };
    let Happened::Finished { item, .. } = &mut event.happened else { return };
    let What::Tool(tool) = &mut item.what else { return };
    // Keep the raw result in detail. Its clipped text is not a second
    // transcript and may contain meaningless fragments of base64.
    tool.output.clear();
    for Sample { at_us, file: image } in frames {
        tool.output.push(Content::Text { text: format!("Frame at {:.6} seconds:", at_us as f64 / 1e6) });
        let content = Fingerprint { size: image.file.size, sha256: image.file.sha256.clone() };
        tool.output.push(Content::ImageRef {
            mime: image.file.media_type.clone(),
            content,
            source: Box::new(image.into()),
        });
    }
}
