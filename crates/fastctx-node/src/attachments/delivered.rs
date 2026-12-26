//! Attachment receipts are indexed by delivery identity. The files stay beside
//! the conversation; recording concurrent deliveries never replaces its book.
//! There is one row for each delivery, kept as long as the conversation is.

use crate::{Node, records};
use fastctx_platform::sync::Mutex;
use fastctx_types::attachments::Attachment;
use fastctx_types::layout::ConversationDir;
use fastctx_types::residents::{Notice, Pending};
use fastctx_types::session::attachments::Receipts;
use fastctx_types::{NoticeId, ResidentId};
use std::{
    collections::{BTreeMap, HashSet},
    io,
};
pub(super) const FAMILY: &str = "delivered-attachments";

pub(crate) fn prepare(directory: &ConversationDir) -> io::Result<()> {
    records::legacy::map::<Vec<Attachment>>(directory, FAMILY, &directory.attachments().join("delivered.json"))
}
pub(crate) fn record_in(rows: &records::Rows<'_>, inputs: &[Pending]) -> fastctx_storage::Result<()> {
    for input in inputs {
        if let Notice::Attached { message, .. } = &input.delivery.notice
            && !message.attachments.is_empty()
        {
            rows.put(FAMILY, message.delivery.as_str(), &message.attachments)?;
        }
    }
    Ok(())
}
pub(crate) fn inherit(
    directory: &ConversationDir,
    deliveries: impl IntoIterator<Item = (NoticeId, Vec<Attachment>)>,
) -> io::Result<()> {
    prepare(directory)?;
    let mut group = Vec::new();
    for row in deliveries {
        if row.1.is_empty() {
            continue;
        }
        group.push(row);
        if group.len() == 16 {
            keep(directory, std::mem::take(&mut group))?;
        }
    }
    keep(directory, group)
}
fn keep(directory: &ConversationDir, group: Vec<(NoticeId, Vec<Attachment>)>) -> io::Result<()> {
    if group.is_empty() {
        return Ok(());
    }
    let bytes = fastctx_types::json_size(&group)?;
    records::write_at(directory, fastctx_storage::Priority::Interactive, bytes, move |rows| {
        for (id, attachments) in group {
            rows.put(FAMILY, id.as_str(), &attachments)?;
        }
        Ok(())
    })
}
/// Host results use the file identity as the delivery identity.
pub(crate) fn generated(directory: &ConversationDir, wanted: &NoticeId) -> io::Result<Option<Attachment>> {
    prepare(directory)?;
    records::read(directory, |rows| {
        let files: Option<Vec<Attachment>> = rows.get(FAMILY, wanted.as_str())?;
        Ok(files.into_iter().flatten().find(|file| file.id == *wanted))
    })
}

/// Read a single delivery without accumulating the conversation's files.
pub(crate) fn one(directory: &ConversationDir, wanted: &NoticeId) -> io::Result<Option<Attachment>> {
    prepare(directory)?;
    records::read(directory, |rows| {
        // A generated result is indexed by its own id. A user can also
        // attach its state file to a later message; that message may
        // survive a branch or a history cut without the generating item.
        if wanted.as_str().starts_with("sound-") {
            let original: Option<Vec<Attachment>> = rows.get(FAMILY, wanted.as_str())?;
            if let Some(file) = original.into_iter().flatten().find(|file| file.id == *wanted) {
                return Ok(Some(file));
            }
        }
        let mut after = 0;
        loop {
            let page = rows.page::<Vec<Attachment>>(FAMILY, after, 64)?;
            let Some(last) = page.last() else { return Ok(None) };
            after = last.0;
            if let Some(file) = page.into_iter().flat_map(|(_, files)| files).find(|file| file.id == *wanted) {
                return Ok(Some(file));
            }
        }
    })
}

pub(crate) fn all(directory: &ConversationDir) -> io::Result<Vec<Attachment>> {
    prepare(directory)?;
    records::read(directory, |rows| {
        let mut files = Vec::new();
        let mut known = HashSet::new();
        let mut after = 0;
        loop {
            let page = rows.page::<Vec<Attachment>>(FAMILY, after, 128)?;
            let Some(last) = page.last() else { break };
            after = last.0;
            for attachment in page.into_iter().flat_map(|(_, files)| files) {
                if known.insert(attachment.id.clone()) {
                    files.push(attachment);
                }
            }
        }
        Ok(files)
    })
}
pub(crate) struct Kept {
    directory: ConversationDir,
    book: Mutex<BTreeMap<NoticeId, Vec<Attachment>>>,
}
pub(crate) fn of(node: &Node, resident: &ResidentId) -> Kept {
    at(node.world.conversation(resident))
}
/// The receipts kept in the conversation `directory`.
pub(crate) fn at(directory: ConversationDir) -> Kept {
    Kept { directory, book: Mutex::new(BTreeMap::new()) }
}
impl Receipts for Kept {
    fn of(&self, delivery: &NoticeId) -> Vec<Attachment> {
        if let Some(row) = self.book.lock().get(delivery).cloned() {
            return row;
        }
        let result = prepare(&self.directory)
            .and_then(|()| records::read(&self.directory, |rows| rows.get(FAMILY, delivery.as_str())));
        let row: Vec<Attachment> = match result {
            Ok(row) => row.unwrap_or_default(),
            Err(error) => {
                eprintln!("reading attachment receipts for {}: {error}", self.directory.path().display());
                return Vec::new();
            }
        };
        self.book.lock().insert(delivery.clone(), row.clone());
        row
    }
}
