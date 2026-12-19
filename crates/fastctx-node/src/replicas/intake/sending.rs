//! Keep the submission alive after the command's short wait. Pending
//! notices expire as each individual submission finishes.

use super::{Answering, GONE_FOR, Slot, Work, send_one};
use crate::{Node, replicas::told::Of};
use futures_util::{StreamExt, stream};
use std::{sync::Arc, time::Duration};

pub(super) async fn send(node: &Arc<Node>, found: Vec<(Slot, Work)>, answering: Answering, within: Option<Duration>) {
    if found.is_empty() {
        return;
    }
    let mut notices = Vec::new();
    let mut wait = within;
    let work = found
        .into_iter()
        .map(|(slot, work)| {
            let ticket = if within.is_some() {
                let live = Arc::new(());
                if let Ok(copy) = slot.try_lock() {
                    let note = if matches!(work, Work::Gone) {
                        // A removed note is checked again after its grace period.
                        wait = within.map(|limit| limit + GONE_FOR);
                        "checking removal; synchronization is pending"
                    } else {
                        "saved locally; synchronization is pending"
                    };
                    notices.push((
                        Of::document(&copy),
                        format!("{}: {note}", copy.path.display()),
                        Arc::downgrade(&live),
                    ));
                }
                Some(live)
            } else {
                None
            };
            (slot, work, ticket)
        })
        .collect::<Vec<_>>();
    let working = node.clone();
    let sending = fastctx_platform::task::spawn(async move {
        stream::iter(work)
            .for_each_concurrent(4, |(slot, work, ticket)| {
                let node = &working;
                async move {
                    let mut copy = slot.lock().await;
                    let result = send_one(node, &mut copy, work, answering).await;
                    drop(ticket);
                    if let Err(error) = result {
                        node.log.line(format_args!("sending what was taken in from {}: {error}", copy.path.display()));
                    }
                }
            })
            .await;
    });
    let finished = match wait {
        Some(limit) => match tokio::time::timeout(limit, sending).await {
            Ok(result) => result,
            Err(_) => {
                for (of, said, task) in notices {
                    if task.strong_count() > 0 {
                        node.replicas.told.waiting(of, said, task);
                    }
                }
                return;
            }
        },
        None => sending.await,
    };
    if let Err(error) = finished {
        node.log.line(format_args!("synchronizing working copies: {error}"));
    }
}
