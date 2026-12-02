//! A permanent preflight refusal is durable without claiming host acceptance.
//! There is one for each input a host refused for good, kept as long as the
//! conversation is.

use crate::Node;
use fastctx_types::{
    NoticeId, ResidentId,
    ipc::Failure,
    residents::{Landed, Pending, PendingState},
    session::{Happened, Health, HealthKind, SessionEvent},
};
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};

#[derive(Clone, Serialize, Deserialize)]
struct Refused {
    pending: Pending,
    failure: Failure,
    at: jiff::Timestamp,
    /// It was handed out toward its host, with no word back of it: it may
    /// have been read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unsure: bool,
}

impl Refused {
    /// What the conversation says of it.
    fn said(&self, key: &NoticeId) -> String {
        let how = if self.unsure { super::words::UNSURE } else { super::words::NOT_SENT };
        format!("{how} {key}: {}", self.failure.message)
    }
}

pub(crate) fn prepare(directory: &fastctx_types::layout::ConversationDir) -> io::Result<()> {
    crate::records::legacy::directory::<Refused>(directory, "host-refusals", &directory.book("host-refusals"))
}
pub(crate) fn contains(directory: &fastctx_types::layout::ConversationDir, input: &NoticeId) -> io::Result<bool> {
    prepare(directory)?;
    crate::records::read(directory, |rows| Ok(rows.get::<Refused>("host-refusals", input.as_str())?.is_some()))
}
pub(crate) fn get(node: &Node, id: &ResidentId, input: &NoticeId) -> io::Result<Option<Failure>> {
    let directory = node.world.conversation(id);
    prepare(&directory)?;
    crate::records::read(&directory, |rows| {
        Ok(rows.get::<Refused>("host-refusals", input.as_str())?.map(|row| marked(row.failure)))
    })
}

/// The caller proves that no host command capable of consuming this input ran.
/// Keep the words and refusal first; an interrupted cleanup repeats from this record.
pub(crate) async fn reject(
    node: &Arc<Node>,
    id: &ResidentId,
    input: &NoticeId,
    error: Failure,
) -> Result<Landed, Failure> {
    match refuse(node, id, input, error.clone(), false, false).await? {
        Some(refused) => Err(marked(refused.failure)),
        None => Err(error),
    }
}

/// Refuses `input` for good, as `reject` does, only where it still waits:
/// one gone on toward its host meanwhile is left to its own receipt.
/// Whether it stands refused.
pub(crate) async fn reject_waiting(
    node: &Arc<Node>,
    id: &ResidentId,
    input: &NoticeId,
    error: Failure,
) -> Result<bool, Failure> {
    Ok(refuse(node, id, input, error, true, false).await?.is_some())
}

/// Refuses `input` for good, as `reject` does, only where it still waits:
/// the refusal as its sender is to take it, where it stands refused.
pub(crate) async fn reject_if_waiting(
    node: &Arc<Node>,
    id: &ResidentId,
    input: &NoticeId,
    error: Failure,
) -> Result<Option<Failure>, Failure> {
    Ok(refuse(node, id, input, error, true, false).await?.map(|refused| marked(refused.failure)))
}

/// Refuses `input` for good where it still waits, as `reject_waiting` does,
/// saying it was handed out toward its host with no word back of it: it may
/// have been read, and nothing will come of it. Whether it stands refused.
pub(crate) async fn reject_unsure(
    node: &Arc<Node>,
    id: &ResidentId,
    input: &NoticeId,
    error: Failure,
) -> Result<bool, Failure> {
    Ok(refuse(node, id, input, error, true, true).await?.is_some())
}

/// Refuses `input` for good, wherever it is, as handed out toward its host
/// with no word back of it, as `reject_unsure` says: for what the host was
/// handed and never told of. Whether it stands refused.
pub(crate) async fn reject_handed(
    node: &Arc<Node>,
    id: &ResidentId,
    input: &NoticeId,
    error: Failure,
) -> Result<bool, Failure> {
    Ok(refuse(node, id, input, error, false, true).await?.is_some())
}

/// Whether asking again cannot change `error`: the destination kept a final
/// refusal (`reported`), or refused for good, as a sealed conversation or a
/// deleted one does (`obligations::permanent`).
pub(crate) fn settled(error: &Failure) -> bool {
    reported(error) || crate::obligations::permanent(error)
}

/// Keeps `input` refused with `error`, where it is kept and, with
/// `waiting_only`, still waits; `unsure`, as handed out with no word back of
/// it. The refusal kept, as it was where it was kept before; what follows it
/// is done again each time, so a refusal whose following failed is made good
/// by refusing it again.
async fn refuse(
    node: &Arc<Node>,
    id: &ResidentId,
    input: &NoticeId,
    error: Failure,
    waiting_only: bool,
    unsure: bool,
) -> Result<Option<Refused>, Failure> {
    let (saving, recipient, key, offered) = (node.clone(), id.clone(), input.clone(), error);
    let kept = fastctx_platform::task::spawn_blocking(move || -> io::Result<Option<Refused>> {
        let directory = saving.world.conversation(&recipient);
        prepare(&directory)?;
        crate::inbox::storage::initialize(&directory)?;
        crate::session_record::prepare(&directory)?;
        let saved = crate::records::write_at(&directory, fastctx_storage::Priority::Interactive, 2048, move |rows| {
            let refused = match rows.get::<Refused>("host-refusals", key.as_str())? {
                Some(row) => row,
                None => {
                    let Some(pending) = rows.get::<Pending>("pending-inputs", key.as_str())? else { return Ok(None) };
                    if waiting_only && pending.state != PendingState::Waiting {
                        return Ok(None);
                    }
                    Refused { pending, failure: offered, at: jiff::Timestamp::now(), unsure }
                }
            };
            let text = refused.said(&key);
            let event = SessionEvent {
                at: refused.at,
                happened: Happened::Health { turn: None, health: Health { kind: HealthKind::Error, text } },
            };
            rows.put("host-refusals", key.as_str(), &refused)?;
            let changed = rows.event(&format!("host-refused:{key}"), &event)?;
            rows.delete("pending-inputs", key.as_str())?;
            Ok(Some((refused, event, changed)))
        })?;
        if let Some((refused, event, changed)) = saved {
            if changed {
                saving.watchers.publish(&recipient, &event);
            }
            Ok(Some(refused))
        } else {
            Ok(None)
        }
    })
    .await
    .map_err(failure)?
    .map_err(failure)?;
    let Some(refused) = kept else { return Ok(None) };
    if refused.unsure {
        crate::composer::uncertain(node, id, input, &refused.said(input)).await?;
    } else {
        crate::composer::rejected(node, id, input, &refused.failure.message).await?;
    }
    let (saving, recipient, key, result) = (node.clone(), id.clone(), input.clone(), refused.clone());
    fastctx_platform::task::spawn_blocking(move || -> io::Result<()> {
        let text = result.said(&key);
        saving.residents.change_now(&saving.world, &recipient, |now| {
            now.trouble = Some(fastctx_types::residents::Trouble { at: result.at, text });
        })?;
        super::retry::clear_now(&saving, &recipient, &key)
    })
    .await
    .map_err(failure)?
    .map_err(failure)?;
    Ok(Some(refused))
}

/// The destination recorded a final preflight failure using the existing told contract.
pub(crate) fn reported(error: &Failure) -> bool {
    error.not_run && error.code == Some(fastctx_types::ipc::FailureCode::Told)
}

fn marked(mut error: Failure) -> Failure {
    error.not_run = true;
    error.code = Some(fastctx_types::ipc::FailureCode::Told);
    error
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}
