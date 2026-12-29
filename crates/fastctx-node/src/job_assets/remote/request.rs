//! A transfer is finished on a verified receipt or when the original
//! identity is gone. Only the executor may record a successful receipt.

use super::{Arc, Node, Transfer};
use fastctx_types::{
    access::Purpose,
    ipc::FailureCode,
    remote::{RemoteCall, RemoteReply},
};

pub(super) async fn collect(node: &Arc<Node>, transfer: &Transfer, retry: bool) -> bool {
    let from = &transfer.sender;
    let who = &from.account;
    let Some(link) = node.link_of(&who.hub) else { return false };
    if !link.view_current() {
        return false;
    }
    let view = link.view();
    if view.member(&from.machine).is_none_or(|m| m.key.as_bytes() != &from.device)
        || view.account(&who.account).is_none_or(|a| a.opened != from.opened)
    {
        return unavailable(node, transfer, "the original machine or account is no longer a member");
    }
    let Some(machine) = view.member(&from.machine).filter(|m| m.online) else { return false };
    if !transfer.valid(node, &link) {
        return false;
    }
    let name = machine.name.clone();
    drop(view);
    let facts = crate::facts::declared(node, &link, &name, &who.account).await;
    let Ok(Ok(RemoteReply::Facts(facts))) = facts else { return false };
    if !facts.collect_output {
        // Older executors keep their logs as before.
        return true;
    }
    if !transfer.valid(node, &link) {
        return false;
    }
    let unmanaged =
        node.residents.about(&transfer.capture.resident).is_some_and(|(about, _)| !about.world_managed());
    let compact = if !unmanaged && facts.compact_jobs {
        super::compact::collect(node, &link, &name, transfer, retry).await
    } else {
        None
    };
    let result = match compact {
        Some(result) => result,
        None if transfer.valid(node, &link) => {
            let call = RemoteCall::CollectOutput { capture: Box::new(transfer.capture.clone()), step: None };
            let feed = if unmanaged {
                super::receive::release_unmanaged(node.clone(), link.clone(), transfer.clone())
            } else {
                fastctx_platform::readings::counter("jobs.output.streamed").add(1);
                super::receive::feed(node.clone(), link.clone(), transfer.clone())
            };
            link.call_with_stream(&name, &who.account, Purpose::Hands, call, feed).await
        }
        None => return false,
    };
    let failure = match result {
        Ok(Ok(RemoteReply::Set)) => None,
        Ok(Ok(_)) => Some("unexpected collection reply".into()),
        Ok(Err(failure))
            if matches!(
                failure.code,
                Some(
                    FailureCode::Deleted
                        | FailureCode::OriginalGone
                        | FailureCode::OutputNotRetained
                        | FailureCode::SourceMissing
                )
            ) =>
        {
            return unavailable(node, transfer, &failure.message);
        }
        Ok(Err(failure)) => Some(failure.message),
        Err(error) => Some(error.to_string()),
    };
    let changed = node.said.changed(&transfer.capture.resident, "remote-output", failure.as_deref());
    if let Some(why) = failure {
        fastctx_platform::readings::counter("jobs.output.interrupted").add(1);
        if changed {
            node.log.line(format_args!("collecting output of {} from {name}: {why}", transfer.capture.job));
        }
        return false;
    }
    fastctx_platform::readings::counter(if unmanaged { "jobs.output.receipt_only" } else { "jobs.output.collected" })
        .add(1);
    true
}

fn unavailable(node: &Node, transfer: &Transfer, why: &str) -> bool {
    fastctx_platform::readings::counter("jobs.output.unavailable").add(1);
    node.log.line(format_args!("cannot collect {} from {}: {why}", transfer.capture.job, transfer.sender.machine));
    true
}
