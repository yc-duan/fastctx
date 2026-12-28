//! A top-level completion is already durable in the owner's outbox.
//! A live executor can settle it directly. A lost reply leaves the same
//! idempotent receipt for mail; it never authorizes a second execution.

use super::{Acting, Node, Written};
use fastctx_platform::readings::counter;
use fastctx_types::{access::Purpose, delivery_control::ControlLetter, ipc::Failure, remote::RemoteReply};
use std::{collections::HashSet, sync::Arc, time::Duration};

pub(super) async fn deliver(
    node: &Arc<Node>,
    slow: &mut HashSet<Written>,
    acting: &Acting,
    destination: &Written,
    command: &ControlLetter,
) -> Option<Result<(), Failure>> {
    if slow.contains(destination) {
        return None;
    }
    let ControlLetter::CompletionReceipt { owner, origin: None, through_exit: false, .. } = command else {
        return None;
    };
    let Ok((link, account)) = node.mailbox(acting, destination, Purpose::Hands) else { return None };
    let view = link.view();
    let name = view.canonical(&destination.name).clone();
    if owner.machine != view.me || !link.compact_jobs(&name, &account) {
        return None;
    }
    drop(view);
    let call = link.call(&name, &account, Purpose::Hands, command.call());
    match tokio::time::timeout(Duration::from_secs(2), call).await {
        Ok(Ok(Ok(RemoteReply::Set))) => {
            counter("jobs.delivery.online").add(1);
            Some(Ok(()))
        }
        Ok(Ok(Err(failure))) => Some(Err(failure)),
        _ => {
            counter("jobs.delivery.resume_mail").add(1);
            slow.insert(destination.clone());
            None
        }
    }
}
