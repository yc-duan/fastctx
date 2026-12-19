//! The node's queue keeps only the identity of a released use. It is written
//! before deleting the pin index. A fork still using that pin will enqueue
//! its own release when deleted, including after a restart.

use super::*;
use crate::records::Rows;
use fastctx_storage::{Database, Priority};
use fastctx_types::account_records::{Request, Response};
use fastctx_types::storage::{Original, Use};
use std::time::Duration;

const FAMILY: &str = "file-releases";
const SCOPE: &str = "@node";
static READY: tokio::sync::Notify = tokio::sync::Notify::const_new();

#[derive(Serialize, Deserialize)]
struct Release {
    source: String,
    original: Original,
    reference: Use,
    pin: Vec<u8>,
}

impl Release {
    fn id(&self) -> String {
        format!("{}:{}", self.source, self.reference.attachment)
    }
}

/// Enqueue an unused upload in the same transaction as the draft edit.
pub(super) fn detached(rows: &Rows<'_>, file: &Attachment, pin: Vec<u8>) -> fastctx_storage::Result<()> {
    let Some(key) = file.original.as_deref() else { return Ok(()) };
    let task = Release {
        source: rows.conversation().to_owned(),
        original: key.clone(),
        reference: Use { conversation: file.conversation().clone(), attachment: file.id.clone() },
        pin,
    };
    rows.scoped(SCOPE).put(FAMILY, &task.id(), &task)
}

/// The holder has just added a reference, but the home has confirmed
/// deletion without accepting it.
pub(super) async fn cancelled(node: &Node, file: &Attachment) -> fastctx_storage::Result<()> {
    let Some(original) = file.original.as_deref().cloned() else { return Ok(()) };
    let task = Release {
        source: SCOPE.to_string(),
        original,
        reference: Use { conversation: file.conversation().clone(), attachment: file.id.clone() },
        pin: Vec::new(),
    };
    node.database
        .write_at(Priority::Background, 1024, move |db| Rows::in_transaction(db, SCOPE).put(FAMILY, &task.id(), &task))
        .await?;
    wake();
    Ok(())
}

/// Called after the irreversible deletion fence, including interrupted
/// purges. Each page is durable before its source rows can disappear.
pub(crate) fn stage(database: &Database, name: &str) -> fastctx_storage::Result<()> {
    if !matches!(Kind::of(name), Some(Kind::Home(_))) {
        return Ok(());
    }
    let mut after = 0i64;
    loop {
        let pins = database.read_background_now(|db| {
            let mut statement = db.prepare_cached(
                "SELECT position,body,arrival FROM conversation_records WHERE conversation=?1
                 AND family IN ('attachment-pins','file-reservations') AND position>?2 ORDER BY position LIMIT 64",
            )?;
            let rows = statement.query_map((name, after), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?, row.get::<_, Vec<u8>>(2)?))
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })?;
        let Some(last) = pins.last() else { return Ok(()) };
        after = last.0;
        let mut pending = Vec::new();
        for (_, body, pin) in pins {
            let file: Attachment = crate::records::decode(&body)?;
            if let Some(original) = file.original.as_deref() {
                pending.push(Release {
                    source: name.to_owned(),
                    original: original.clone(),
                    reference: Use { conversation: file.conversation().clone(), attachment: file.id },
                    pin,
                });
            }
        }
        if !pending.is_empty() {
            database.write_now_at(Priority::Background, pending.len() * 1024, move |db| {
                let rows = Rows::in_transaction(db, SCOPE);
                for release in pending {
                    rows.put(FAMILY, &release.id(), &release)?;
                }
                Ok(())
            })?;
        }
    }
}

pub(crate) fn wake() {
    READY.notify_one();
}

enum State {
    Purging,
    Shared,
    Last,
}

async fn release(node: &Arc<Node>, task: Release) -> Result<bool, String> {
    let (source, pin) = (task.source.clone(), task.pin.clone());
    let state = node
        .database
        .read(move |db| {
            // The purge runs in batches. Two forks being purged together
            // must not both retire their release while each sees the other
            // still pinned. Check both conditions in the same snapshot.
            db.prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM conversation_records
                     WHERE conversation=?1 AND family IN ('attachment-pins','file-reservations') AND arrival=?2),
                   EXISTS(SELECT 1 FROM conversation_records WHERE family='attachment-pins' AND arrival=?2)",
            )?
            .query_row((source, pin), |row| {
                Ok(if row.get::<_, bool>(0)? {
                    State::Purging
                } else if row.get::<_, bool>(1)? {
                    State::Shared
                } else {
                    State::Last
                })
            })
            .map_err(Into::into)
        })
        .await
        .map_err(|e| e.to_string())?;
    let identity = task.id();
    match state {
        State::Purging => return Ok(false),
        State::Shared => {}
        State::Last => {
            let account = task.original.account.clone();
            let Some(link) = node.link_of(&account.hub) else { return Ok(false) };
            if !matches!(link.status(), fastctx_net::link::Status::Online { .. }) || !link.view().storage {
                return Ok(false);
            }
            let request = Request::ReleaseFile { original: task.original, reference: task.reference };
            match link.account_records(&account.account, request).await? {
                Response::Released => (),
                Response::Conflict { .. } => return Ok(false),
                _ => return Err("no confirmation for the file release".into()),
            }
        }
    }
    node.database
        .write_at(Priority::Background, 128, move |db| {
            Rows::in_transaction(db, SCOPE).delete(FAMILY, &identity)?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(true)
}

async fn pass(node: &Arc<Node>) -> Result<bool, String> {
    let (mut after, mut retry) = (0, false);
    let mut error = None;
    loop {
        let page = node
            .database
            .read(move |db| Rows::in_transaction(db, SCOPE).page::<Release>(FAMILY, after, 32))
            .await
            .map_err(|e| e.to_string())?;
        let Some(last) = page.last() else { break };
        after = last.0;
        for (_, task) in page {
            match release(node, task).await {
                Ok(done) => retry |= !done,
                Err(why) => {
                    error = Some(why);
                }
            }
        }
    }
    match error {
        Some(why) => Err(why),
        None => Ok(retry),
    }
}

pub(crate) fn start(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut previous = None;
            loop {
                let outcome = pass(&node).await;
                let interval = if matches!(outcome, Ok(false)) { 3600 } else { 30 };
                let error = outcome.err();
                if let Some(why) = &error
                    && error != previous
                {
                    node.log.line(format_args!("releasing stored files: {why}"));
                }
                previous = error;
                tokio::select! {
                    ()=READY.notified()=>{},
                    ()=tokio::time::sleep(Duration::from_secs(interval))=>{},
                }
            }
        }
    });
}
