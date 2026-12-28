//! A picture from the exact tool event, not the file that now has its name.
//! The wire carries only a conversation, an event digest and an ordinal.
//! Locate spans here, never accepting byte offsets from the requesting page.

use super::{File, decoded, failed};
use crate::{Node, timeline::reads};
use fastctx_client::timeline_copy;
use fastctx_platform::{sync::Mutex, task};
use fastctx_types::{
    Address,
    attachments::{AttachmentSource, ToolImage},
    ipc::Failure,
};
use serde::{
    Deserialize,
    de::{SeqAccess, Visitor},
};
use sha2::{Digest as _, Sha256};
use std::{
    borrow::Cow,
    collections::VecDeque,
    ops::Range,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

const CHUNK: usize = 1 << 20;
const WHOLE: usize = 64 << 20;
const PICTURES: usize = 4096;
const RECENT: usize = 8;
type Hash = [u8; 32];

/// The first request indexes one bounded event on its machine. Later
/// thumbnails of the same batch read only their own span. No image bytes
/// live in the index, and every read still goes through the scope check.
struct Index {
    hash: Hash,
    turn: String,
    item: String,
    pictures: Vec<Photo>,
}
struct Photo {
    range: Range<usize>,
    mime: String,
}
static INDEX: LazyLock<Mutex<VecDeque<Arc<Index>>>> = LazyLock::new(Default::default);
static ROOM: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

enum Located {
    Inline(File),
    Capture(super::job_picture::Request),
}

fn digest(wanted: &ToolImage) -> Result<Hash, Failure> {
    let object = wanted.record.as_deref().filter(|name| name.len() == 64).ok_or_else(Failure::original_gone)?;
    timeline_copy::decode(object)?.try_into().map_err(|_| Failure::original_gone())
}

pub(super) async fn resolve(
    node: Arc<Node>,
    owner: Address,
    wanted: ToolImage,
    cancel: Arc<AtomicBool>,
) -> Result<File, Failure> {
    let hash = digest(&wanted)?;
    let _permit = ROOM.acquire().await.map_err(failed)?;
    let reader = node.clone();
    let stop = cancel.clone();
    let hit = task::blocking(move || {
        Source { node: &node, owner: &owner, hash, cancel: &cancel, copy: None }.locate(&wanted)
    })
    .await?;
    match hit {
        Located::Inline(file) => Ok(file),
        Located::Capture(request) => request.read(reader, stop).await,
    }
}

/// Only the local viewer, not an agent or a forwarded request. A guest job
/// alone grants no access: the precise event must be readable here first.
pub(crate) async fn replica(node: &Arc<Node>, source: &AttachmentSource, cancel: Arc<AtomicBool>) -> Option<File> {
    let AttachmentSource::ToolImage { owner, tool_image } = source else { return None };
    let hash = digest(tool_image).ok()?;
    if tool_image.item.len() > 8192 || tool_image.image >= PICTURES as u32 {
        return None;
    }
    let (node, owner, wanted) = (node.clone(), owner.clone(), tool_image.clone());
    let _permit = ROOM.acquire().await.ok()?;
    task::blocking(move || {
        let machine = owner.machine.clone().into();
        let current = || crate::timeline::copy::of(&node, &owner.resident, Some(&machine)).ok().flatten();
        let Some(copy) = current() else {
            return super::viewed::last_page(&node, &owner, &wanted, &cancel);
        };
        let holding = copy.library().holding(copy.scope()).ok()??;
        let file = if let Some(run) = super::viewed::indexed(&copy, &owner, &wanted, &hash) {
            run.on_executor(&node, &cancel)?
        } else {
            let view = Source { node: &node, owner: &owner, hash, cancel: &cancel, copy: Some(&copy) };
            match view.locate(&wanted).ok()? {
                Located::Inline(file) => file,
                Located::Capture(run) => run.on_executor(&node, &cancel)?,
            }
        };
        let now = current()?;
        (now.scope() == copy.scope()
            && now.library().holding(now.scope()).ok()?? == holding
            && now.library().refers(now.scope(), &hash).ok()?
            && !cancel.load(Ordering::Relaxed))
        .then_some(file)
    })
    .await
}

struct Source<'a> {
    node: &'a Node,
    owner: &'a Address,
    hash: Hash,
    cancel: &'a AtomicBool,
    copy: Option<&'a timeline_copy::Copy>,
}

impl Source<'_> {
    fn locate(&self, wanted: &ToolImage) -> Result<Located, Failure> {
        let (index, body) = self.index()?;
        if wanted.item != index.item || wanted.turn.as_deref().unwrap_or_default() != index.turn {
            return Err(Failure::original_gone());
        }
        if index.pictures.is_empty() {
            let bytes = body.as_deref().ok_or_else(Failure::original_gone)?;
            let run = super::job_picture::Request::of(self.owner, wanted, bytes).ok_or_else(Failure::original_gone)?;
            return Ok(Located::Capture(run));
        }
        let photo = index.pictures.get(wanted.image as usize).ok_or_else(Failure::original_gone)?;
        let loaded;
        let bytes = match &body {
            Some(whole) => &whole[photo.range.clone()],
            None => {
                loaded = self.bytes(photo.range.clone())?;
                if loaded.len() != photo.range.len() {
                    return Err(Failure::original_gone());
                }
                &loaded[..]
            }
        };
        let data = std::str::from_utf8(bytes).map_err(failed)?;
        decoded(&self.node.world.image_reading(), &photo.mime, data).map(Located::Inline).map_err(failed)
    }

    fn bytes(&self, range: Range<usize>) -> Result<Vec<u8>, Failure> {
        let mut out = Vec::new();
        while out.len() < range.len() {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Failure::not_run("the image read was cancelled"));
            }
            let length = CHUNK.min(range.len() - out.len());
            let offset = (range.start + out.len()) as u64;
            let bytes = match self.copy {
                Some(copy) => timeline_copy::object(copy, &self.hash, offset, length as u32)?,
                None => reads::object(self.node, &self.owner.resident, &self.hash, offset, length as u32)?,
            }
            .ok_or_else(Failure::original_gone)?;
            if bytes.is_empty() {
                break;
            }
            let end = bytes.len() < length;
            out.extend_from_slice(&bytes);
            if end {
                break;
            }
        }
        Ok(out)
    }

    fn index(&self) -> Result<(Arc<Index>, Option<Vec<u8>>), Failure> {
        if let Some(found) = INDEX.lock().iter().find(|v| v.hash == self.hash).cloned() {
            return Ok((found, None));
        }
        let bytes = self.bytes(0..WHOLE)?;
        if <Hash>::from(Sha256::digest(&bytes)) != self.hash {
            return Err(Failure::original_gone());
        }
        let index = Arc::new(index(self.hash, &bytes)?);
        if index.pictures.is_empty() {
            return Ok((index, Some(bytes)));
        }
        let mut cache = INDEX.lock();
        while cache.len() >= RECENT {
            cache.pop_front();
        }
        cache.push_back(index.clone());
        Ok((index, Some(bytes)))
    }
}

// Only borrow the canonical base64 strings produced by the timeline writer.
// Skip unrelated fields and large text results without materializing them.
#[derive(Deserialize)]
struct Event<'a> {
    event: &'a str,
    #[serde(borrow)]
    turn: Cow<'a, str>,
    #[serde(borrow)]
    item: Item<'a>,
}
#[derive(Deserialize)]
struct Item<'a> {
    kind: &'a str,
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow, deserialize_with = "pictures")]
    output: Vec<Block<'a>>,
}
#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    mime: Option<&'a str>,
    base64: Option<&'a str>,
}
fn pictures<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Vec<Block<'de>>, D::Error> {
    struct Images;
    impl<'de> Visitor<'de> for Images {
        type Value = Vec<Block<'de>>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a tool's output blocks")
        }
        fn visit_seq<S: SeqAccess<'de>>(self, mut items: S) -> Result<Self::Value, S::Error> {
            let mut found = Vec::new();
            while let Some(block) = items.next_element::<Block<'de>>()? {
                if block.kind == "image" && found.len() < PICTURES {
                    found.push(block)
                }
            }
            Ok(found)
        }
    }
    source.deserialize_seq(Images)
}

fn index(hash: Hash, bytes: &[u8]) -> Result<Index, Failure> {
    let record: Event<'_> = serde_json::from_slice(bytes).map_err(|_| Failure::original_gone())?;
    let item = record.item;
    if !matches!(record.event, "began" | "updated" | "finished")
        || item.kind != "tool"
        || item.id.len() > 8192
        || record.turn.len() > 8192
    {
        return Err(Failure::original_gone());
    }
    let pictures = item
        .output
        .into_iter()
        .map(|part| {
            let data = part.base64.ok_or_else(Failure::original_gone)?;
            let mime = part.mime.filter(|mime| mime.len() <= 128).ok_or_else(Failure::original_gone)?;
            let start =
                (data.as_ptr() as usize).checked_sub(bytes.as_ptr() as usize).ok_or_else(Failure::original_gone)?;
            let end =
                start.checked_add(data.len()).filter(|end| *end <= bytes.len()).ok_or_else(Failure::original_gone)?;
            Ok(Photo { range: start..end, mime: mime.to_string() })
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    Ok(Index { hash, turn: record.turn.into_owned(), item: item.id.into_owned(), pictures })
}
