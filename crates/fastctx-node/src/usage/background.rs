//! Background organization has no synthetic conversation and no price
//! estimate. Each request uses only the deltas the login actually reported.

use super::{calls::Detail, ledger::Entry};
use crate::{Node, background::Answer};
use fastctx_hosts::codex::background::{Charge, Usage};
use fastctx_types::{
    access::{Acting, HubAccount},
    usage_calls::CallSource,
};
use std::{io, path::Path, sync::Arc};

/// One bounded feed per ephemeral thread. A turn can be cancelled or
/// its host can exit before it returns a final accounting receipt.
pub(crate) fn live_usage(node: &Arc<Node>, account: &HubAccount, dir: &Path, purpose: &'static str) -> Usage {
    let (send, mut receive) = tokio::sync::mpsc::channel::<Arc<Charge>>(32);
    let node = Arc::downgrade(node);
    let source = Arc::new((account.clone(), dir.to_owned()));
    fastctx_platform::task::spawn(async move {
        while let Some(charge) = receive.recv().await {
            let Some(owner) = node.upgrade() else { break };
            let current = source.clone();
            let result = fastctx_platform::task::spawn_blocking(move || {
                record(&owner, &current.0, "codex", &current.1, &[charge], purpose)
            })
            .await;
            if !matches!(result, Ok(Ok(()))) {
                fastctx_platform::readings::counter("usage.background.live_write_failed").add(1);
            }
            if let Some(owner) = node.upgrade() {
                super::after_reading(&owner, "codex", &source.1).await;
            }
        }
    });
    send
}

pub(crate) fn background(
    node: &Node,
    account: &HubAccount,
    runner: &fastctx_types::memories::Runner,
    answer: &Answer,
    purpose: &str,
) -> io::Result<()> {
    record(node, account, runner.host.name(), &runner.dir, &answer.charges, purpose)
}

fn record(
    node: &Node,
    account: &HubAccount,
    host: &str,
    dir: &Path,
    charges: &[Arc<Charge>],
    purpose: &str,
) -> io::Result<()> {
    if charges.is_empty() {
        return Ok(());
    }
    let prefix = if purpose == "organize_memories" { "memory" } else { purpose };
    let path = super::ledger(node, host, dir);
    super::with_book(node, &path, |book| {
        for charge in charges {
            // Both paths use the original usage event's identity. A
            // reroute later in the turn cannot change the model or key.
            let key =
                format!("{prefix}:{}:{}:{}", charge.thread, charge.turn.as_deref().unwrap_or(""), charge.sequence);
            if book.keys.contains_key(&key) {
                continue;
            }
            book.commit(
                &path,
                Entry::Tokens {
                    at: charge.timing.ended_at,
                    who: Some(account.clone()),
                    with: Vec::new(),
                    model: charge.model.clone(),
                    tokens: charge.tokens.as_ref().map(super::tokens_of).unwrap_or_default(),
                    key: Some(key),
                    call: Some(Detail {
                        conversation: None,
                        acting: Acting::Accounts { accounts: vec![account.clone()] },
                        turn: charge.turn.clone(),
                        source: CallSource::Background,
                        agent: None,
                        effort: charge.effort.clone(),
                        timing: charge.timing.clone(),
                        outcome: charge.outcome,
                        phase: charge.phase,
                        observed: charge.tokens.is_some(),
                        codex_rate: book
                            .subscription
                            .as_ref()
                            .filter(|_| host == "codex" && charge.tokens.is_some())
                            .map(|_| node.usage.prices.quote(&charge.model, charge.service_tier.as_deref())),
                        purpose: Some(purpose.to_string()),
                    }),
                },
            )?;
        }
        Ok(())
    })
}
