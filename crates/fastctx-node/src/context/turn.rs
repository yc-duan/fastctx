//! Between native turns, send changed named context with the next input. Only
//! its receipt is journaled; account bodies remain in memory until the host
//! accepts them into its own conversation record.
use crate::Node;
use fastctx_types::{ResidentId, ipc::Failure};
use std::sync::Arc;
use std::time::Duration;

/// How long a turn's first words wait for its context to be read afresh:
/// what is not read by then goes with a later answer of the turn.
const AFRESH_WAITS: Duration = Duration::from_secs(2);
/// How long a turn's first words wait for an answer of the conversation to
/// let go of the context it holds, after which they go without it.
const HELD_WAITS: Duration = Duration::from_secs(2);

/// The context a turn's first words carry: its notes, the receipt the turn
/// acknowledges once its words went in, and what holds it for them.
pub(crate) type Opening = (Vec<String>, Option<super::Receipt>, Option<super::Opening>);

/// Reads the conversation's context afresh for a turn about to start, its
/// plan from its hub. The caller holds the management read gate and the
/// speech lock, and has confirmed that neither the node nor the native host
/// has a running turn.
/// What a new turn's first words carry: the conversation's context read
/// afresh for it (`read_afresh`), then read and held for them (`opening`).
pub(crate) async fn for_turn(node: &Arc<Node>, id: &ResidentId) -> Result<Opening, Failure> {
    if node.earlier.turn_context_held() && node.earlier.collect_held() {
        // As before: no refresh in the background writes the blocks between
        // their reading afresh and their telling, and no answer comes between.
        let refreshing = node.contexts.refreshing(id);
        let _refreshing = refreshing.lock().await;
        afresh(node, id, true).await?;
        let (notes, receipt) = read(node, id).await?;
        let receipt = (!notes.is_empty()).then_some(receipt);
        return Ok((notes, receipt, None));
    }
    read_afresh(node, id).await?;
    opening(node, id).await
}

async fn read_afresh(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    if node.earlier.turn_context_held() {
        // No refresh in the background writes its blocks meanwhile.
        let refreshing = node.contexts.refreshing(id);
        let _refreshing = refreshing.lock().await;
        return afresh(node, id, true).await;
    }
    // Read in a task of its own, one at a time for each conversation, which
    // the words wait for a moment at most: what a hub or another machine has
    // not answered by then goes with a later answer, as the reading writes it.
    let mut reading = super::updates::afresh(node, id, |node, id| {
        Box::pin(async move {
            let gate = node.residents.management(&id)?;
            let _using = gate.read().await;
            let _through = fastctx_platform::doing::held_through("context");
            let refreshing = node.contexts.refreshing(&id);
            let _refreshing = refreshing.lock().await;
            node.residents.active(&id)?;
            // It gives way between its parts to what waits to hold the gate
            // alone; what it did not read goes with a later answer.
            let gives_way = !node.earlier.context_refresh_earlier();
            let read = afresh_giving_way(&node, &id, false, &|| gives_way && gate.writer_waits()).await;
            if let Err(failure) = &read {
                node.log.line(format_args!("reading {id}'s context afresh for its turn: {}", failure.message));
            }
            read
        })
    });
    match tokio::time::timeout(AFRESH_WAITS, reading.wait_for(Option::is_some)).await {
        Ok(Ok(read)) => match read.clone() {
            Some(Err(message)) => Err(Failure::new(message)),
            _ => Ok(()),
        },
        _ => Ok(()),
    }
}

/// What the conversation's context says for a turn's first words, read
/// under the lock that each answer reads it under and held for them
/// (`context::reserve_opening`). Where an answer holds it still after a
/// moment, the words go without it, and a later answer tells it.
async fn opening(node: &Arc<Node>, id: &ResidentId) -> Result<Opening, Failure> {
    if node.earlier.collect_held() {
        // Answers hold the conversation alone: none comes between.
        let (notes, receipt) = read(node, id).await?;
        let receipt = (!notes.is_empty()).then_some(receipt);
        return Ok((notes, receipt, None));
    }
    let until = tokio::time::Instant::now() + HELD_WAITS;
    loop {
        {
            let collecting = super::collecting(node, id);
            let _collecting = collecting.lock().await;
            let (notes, receipt) = read(node, id).await?;
            if notes.is_empty() {
                return Ok((notes, None, None));
            }
            if let Some(held) = super::reserve_opening(node, id, &receipt) {
                return Ok((notes, Some(receipt), Some(held)));
            }
        }
        let left = until.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return Ok((Vec::new(), None, None));
        }
        super::released(node, id, left).await;
    }
}

/// What this machine alone says, brought up to date, and every block as it
/// stands now.
async fn read(node: &Arc<Node>, id: &ResidentId) -> Result<(Vec<String>, super::Receipt), Failure> {
    super::blocking::with(node, id, |node, id| {
        super::refresh_local_now(node, id)?;
        super::collect(node, id)
    })
    .await
    .map_err(crate::record_migration::failure)
}

/// Reads every part of the conversation's context afresh, its plan from its
/// hub, holding its refresh lock. Where `with_guide`, the plan's place too:
/// as the turn's words wait for it. Where they wait a moment at most, the
/// place is read between turns alone, by the background, as it changes: one
/// read on into the turn would move the plan under it.
async fn afresh(node: &Arc<Node>, id: &ResidentId, with_guide: bool) -> Result<(), Failure> {
    afresh_giving_way(node, id, with_guide, &|| false).await
}

/// As `afresh`, ending before its next part where `give_way` says so.
async fn afresh_giving_way(
    node: &Arc<Node>,
    id: &ResidentId,
    with_guide: bool,
    give_way: &(dyn Fn() -> bool + Sync),
) -> Result<(), Failure> {
    let (about, town) = node.residents.about(id).ok_or_else(|| Failure::new("the conversation is unavailable"))?;
    let memory = crate::memories::prepare(node, id, town.as_ref(), &about.acting);
    super::blocking::with(node, id, super::refresh_local_now).await.map_err(crate::record_migration::failure)?;
    if with_guide
        && !super::sources::plan_guide(node, id, &about.origin, &about.acting)
            .await
            .map_err(|error| Failure::new(error.to_string()))?
    {
        node.contexts.owe_guide(id);
    }
    // What it reads is read for whatever else waits to read it.
    let revision = super::updates::revision_now(node, id);
    let read = |part| {
        if let Some(revision) = &revision {
            super::updates::read_through(node, id, part, revision);
        }
    };
    if give_way() {
        return Ok(());
    }
    node.plan_reads.invalidate(id);
    if crate::plan::context(node, id, &about.acting).await? {
        read(super::parts::Part::Plan);
    }
    if give_way() {
        return Ok(());
    }
    super::sources::skills(node, id, &about.acting).await?;
    read(super::parts::Part::Skills);
    if give_way() {
        return Ok(());
    }
    super::sources::map(node, id, town.as_ref(), &about.origin, &about.acting).await?;
    read(super::parts::Part::History);
    if !give_way() {
        memory.await;
    }
    Ok(())
}

pub(crate) fn prepend(input: &mut fastctx_hosts::codex::Input, notes: &[String]) {
    if notes.is_empty() {
        return;
    }
    let prefix = notes.join("\n\n");
    use fastctx_hosts::codex::{Input, InputMessage};
    let context = InputMessage { text: prefix.clone(), images: Vec::new() };
    match input {
        Input::Text(text) => {
            *input = Input::Messages(vec![context, InputMessage { text: std::mem::take(text), images: Vec::new() }]);
        }
        Input::Messages(messages) => messages.insert(0, context),
        Input::Skill { text, .. } => text.insert_str(0, &format!("{prefix}\n\n")),
        Input::ToolOutput { output, .. } => output.insert_str(0, &format!("{prefix}\n\n")),
    }
}

pub(crate) fn accepted(node: &Node, id: &ResidentId, receipt: &super::Receipt) -> std::io::Result<()> {
    if let Some(accepted) = super::storage::acknowledge(&node.world, id, receipt)? {
        super::sources::observed(node, id, &accepted)?;
    }
    Ok(())
}
