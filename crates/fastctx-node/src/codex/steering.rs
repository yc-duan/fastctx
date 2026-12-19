//! A turn number acknowledges admission to Codex's pending input. Its
//! userMessage identifies actual incorporation into thread history. A small
//! durable pointer keeps interrupted admissions recoverable until then.

use crate::{Node, delivery, records};
use fastctx_platform::task::blocking;
use fastctx_storage::{Priority, Result as Stored};
use fastctx_types::{NoticeId, ResidentId, layout::ConversationDir};
use std::{collections::HashSet, io, sync::Arc, time::Duration};

mod recovery;
mod settle;
pub(crate) use recovery::resume;

const FAMILY: &str = "codex-steering";

pub(crate) fn record(rows: &records::Rows<'_>, key: &NoticeId, turn: &str, thread: &str) -> Stored<()> {
    rows.put_raw_ordered(FAMILY, key.as_str(), &records::encode(&thread)?, turn.as_bytes())
}

pub(crate) fn pending(rows: &records::Rows<'_>, turn: &str) -> Stored<bool> {
    Ok(rows
        .connection()
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2 AND arrival=?3)",
        )?
        .query_row((rows.conversation(), FAMILY, turn.as_bytes()), |row| row.get(0))?)
}

pub(crate) fn resolved(rows: &records::Rows<'_>, key: &str) -> Stored<()> {
    rows.delete(FAMILY, key)?;
    Ok(())
}

fn belongs(rows: &records::Rows<'_>, key: &str, turn: &str) -> Stored<bool> {
    Ok(rows.connection().prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3 AND arrival=?4)"
    )?.query_row((rows.conversation(), FAMILY, key, turn.as_bytes()), |row| row.get(0))?)
}

pub(crate) async fn observed(node: &Node, id: &ResidentId, turn: &str, key: &str) -> io::Result<()> {
    let (turn, key) = (turn.to_string(), key.to_string());
    delivery::local(&node.world.conversation(id), move |directory| {
        if !records::read(directory, |rows| belongs(rows, &key, &turn))? {
            return Ok(());
        }
        records::write_at(directory, Priority::Normal, 256, move |rows| {
            if belongs(rows, &key, &turn)? {
                resolved(rows, &key)?;
            }
            Ok(())
        })
    })
    .await
}

fn waiting(directory: &ConversationDir, turn: &str) -> io::Result<Vec<(String, String)>> {
    records::read_background(directory, |rows| {
        let mut q = rows.connection().prepare_cached(
            "SELECT identity, body FROM conversation_records WHERE conversation=?1 AND family=?2
             AND arrival=?3 ORDER BY position LIMIT 64",
        )?;
        q.query_map((rows.conversation(), FAMILY, turn.as_bytes()), |row| Ok((row.get(0)?, row.get::<_, Vec<u8>>(1)?)))?
            .map(|row| {
                let (id, body) = row?;
                Ok((id, records::decode(&body)?))
            })
            .collect()
    })
}

/// The terminal worker is the sole reconciler. The host runs outside the
/// speech lock. After a restart either the marker or the draft survives.
pub(crate) async fn check(node: &Arc<Node>, id: &ResidentId, turn: &str) -> io::Result<()> {
    let directory = node.world.conversation(id);
    let mut checked = false;
    loop {
        let (reading, at) = (directory.clone(), turn.to_owned());
        let entries = blocking(move || waiting(&reading, &at)).await?;
        let Some((_, thread)) = entries.first() else { break };
        checked = true;
        let wanted: HashSet<_> = entries.iter().map(|(key, _)| key.clone()).collect();
        let seen = match receipts(node, id, thread, turn, &wanted).await {
            Ok(found) => Some(found),
            Err(error) => {
                node.log.line(format_args!("confirming steered input in {id}, turn {turn}: {error}"));
                None
            }
        };
        let Some(speaking) = node.residents.speaking(id) else { return Ok(()) };
        let _speaking = speaking.lock().await;
        let _holding = node.residents.keep_speaking(id)?;
        for (key, session) in entries {
            let (at, ticket) = (turn.to_string(), key.clone());
            let handover = delivery::local(&directory, move |directory| {
                if !records::read(directory, |rows| belongs(rows, &ticket, &at))? {
                    return Ok(None);
                }
                let key = ticket.parse().map_err(io::Error::other)?;
                delivery::handover(directory, &key)?
                    .ok_or_else(|| io::Error::other("missing steered handover"))
                    .map(Some)
            })
            .await?;
            let Some(handover) = handover else { continue };
            if handover.turn.as_deref() != Some(turn) {
                return Err(io::Error::other("the steered handover changed turns"));
            }
            let same = node.residents.about(id).is_some_and(|(about, _)| about.session.as_ref() == Some(&session));
            let present = seen.as_ref().map(|set| set.contains(&key));
            if present == Some(true) {
                observed(node, id, turn, &key).await?;
            } else {
                settle::missing(node, id, handover, same && present == Some(false)).await?;
            }
        }
    }
    if checked {
        let turn = turn.to_owned();
        blocking(move || {
            records::write_at(&directory, Priority::Normal, 256, move |rows| {
                delivery::terminals::settle_work(rows, &turn).map(|_| ())
            })
        })
        .await?;
    }
    Ok(())
}

async fn receipts(
    node: &Arc<Node>,
    id: &ResidentId,
    thread: &str,
    turn: &str,
    wanted: &HashSet<String>,
) -> Result<HashSet<String>, String> {
    let (about, _) = node.residents.about(id).ok_or("conversation ended")?;
    if about.session.as_deref() != Some(thread) || !about.world_managed() {
        return Err("the conversation changed sessions".into());
    }
    crate::homes::available(node, &about).map_err(|error| error.message)?;
    let host = node.codex.of(node, &about).map_err(|error| error.message)?;
    tokio::time::timeout(Duration::from_secs(30), host.received_in_turn(thread, turn, wanted))
        .await
        .map_err(|_| "Codex did not return a message receipt within 30 seconds".to_string())?
}
