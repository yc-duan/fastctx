//! Older frontends round-trip an upload without its account file key.
//! An existing pin can restore the omitted field. For a separate read,
//! the path supplies at most a directory hint, never a path to open.

use super::{Acting, Attachment, Failure, Node, originals};
use fastctx_net::storage::files;
use fastctx_types::{NoticeId, attachments::AttachmentSource};

pub(super) fn matches(registered: &Attachment, offered: &Attachment) -> bool {
    registered == offered
        || (offered.original.is_none() && registered.original.is_some() && {
            let mut expected = registered.clone();
            expected.original = None;
            expected == *offered
        })
}

fn hint(path: &str) -> Option<(&str, NoticeId)> {
    let mut parts = path.rsplit(['/', '\\']);
    parts.next()?;
    let id = parts.next()?;
    let account = parts.next()?;
    if parts.next()? != "originals" || parts.next()? != "assets" || account.len() != 64 {
        return None;
    }
    let digest = id.strip_prefix("file-")?;
    if digest.is_empty() || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((account, id.parse().ok()?))
}

/// Verify the original against an account the caller acts for and a
/// live use of that exact file. No legacy path can authorize a read.
pub(crate) async fn recover(node: &Node, acting: &Acting, source: &mut AttachmentSource) -> Result<(), Failure> {
    let AttachmentSource::Upload(receipt) = source else { return Ok(()) };
    if receipt.original.is_some() {
        return Ok(());
    }
    let Some((folder, id)) = hint(&receipt.path) else { return Ok(()) };
    for link in node.links() {
        for account in node.accounts_on(&link, acting) {
            let Ok(original) = files::key(&link, &account, id.clone()) else { continue };
            if originals::account_dir(&original) != folder {
                continue;
            }
            let (_, file) = files::get(&link, &original).await.map_err(Failure::new)?;
            let file = file.ok_or_else(Failure::original_gone)?;
            let home = receipt.conversation();
            let live = file.uses.iter().any(|u| {
                u.attachment == receipt.id
                    && u.conversation.resident == home.resident
                    && link.view().same(&u.conversation.machine, &home.machine)
            });
            if !live || file.file != receipt.file {
                return Err(Failure::original_gone());
            }
            receipt.original = Some(Box::new(original));
            return Ok(());
        }
    }
    Err(Failure::refused("the original is not available to this account"))
}
