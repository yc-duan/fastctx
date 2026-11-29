//! Recovery owns no global gate while waiting on account records or a conversation.

use super::intents;
use crate::Node;
use fastctx_types::Address;
use std::sync::Arc;

pub(crate) fn start(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut again = crate::again::Again::default();
            loop {
                let reading = node.clone();
                let loaded = fastctx_platform::task::spawn_blocking(move || -> std::io::Result<_> {
                    let mut owners = Vec::new();
                    for kept in reading.world.kept()? {
                        for intent in intents::pending(&kept.directory)? {
                            owners.push(intent.resident);
                        }
                    }
                    Ok(owners)
                })
                .await
                .map_err(std::io::Error::other)
                .and_then(|result| result);
                match loaded {
                    Ok(owners) => {
                        for owner in owners {
                            schedule(&node, owner);
                        }
                        return;
                    }
                    Err(error) => node.log.line(format_args!("recovering goal operations: {error}")),
                }
                tokio::time::sleep(again.next()).await;
            }
        }
    });
}

pub(crate) fn schedule(node: &Arc<Node>, resident: Address) {
    if node.goals.recovering.lock().insert(resident.clone(), true).is_some() {
        return;
    }
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, resident) = (node.clone(), resident.clone());
        async move {
            let mut again = crate::again::Again::default();
            let mut previous = None;
            loop {
                if let Some(dirty) = node.goals.recovering.lock().get_mut(&resident) {
                    *dirty = false;
                }
                let result = settle(&node, &resident).await;
                match result {
                    Ok(()) => {
                        let mut working = node.goals.recovering.lock();
                        if working.get(&resident).copied().unwrap_or(false) {
                            continue;
                        }
                        working.remove(&resident);
                        break;
                    }
                    Err(error) => {
                        if previous.as_ref() != Some(&error.message) {
                            node.log.line(format_args!("recovering {}'s goal: {}", resident.resident, error.message));
                            previous = Some(error.message);
                        }
                    }
                }
                tokio::time::sleep(again.next()).await;
            }
        }
    });
}

async fn settle(node: &Arc<Node>, resident: &Address) -> Result<(), fastctx_types::ipc::Failure> {
    let gate = crate::control_queue::gate(node, &resident.resident);
    let _action = gate.lock().await;
    let place = if node.is_me(&resident.machine) { resident.resident.to_string() } else { resident.key() };
    let _place = node.places.using(&place).await;
    let directory = node.world.owner(&node.names(), resident);
    if node.is_me(&resident.machine)
        && super::lifecycle::hold(node, &resident.resident)
            .await
            .map_err(|error| fastctx_types::ipc::Failure::new(error.to_string()))?
            .is_some()
    {
        let cached = node.goals.views.lock().get(&resident.resident).cloned();
        if let Some(view) = cached {
            super::operations::apply(node, &resident.resident, &view).await?;
        } else {
            super::operations::bounded(node.goals.context.set(&resident.resident, "goal", "", super::words::CHANGED))
                .await?;
        }
    }
    loop {
        let reading = directory.clone();
        let pending = fastctx_platform::task::spawn_blocking(move || intents::pending(&reading))
            .await
            .map_err(|e| fastctx_types::ipc::Failure::new(e.to_string()))?
            .map_err(|e| fastctx_types::ipc::Failure::new(e.to_string()))?;
        if pending.is_empty() {
            break;
        }
        for mut intent in pending {
            super::operations::finish(node, &mut intent).await?;
        }
    }
    Ok(())
}
