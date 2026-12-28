//! A run answer becomes heard only when its host confirms that answer. All
//! authenticated aliases and retirement of the answer commit in one transaction.

use crate::{Node, records};
use fastctx_types::run::{JobDelivery, RunReply, RunState};
use fastctx_types::{Address, JobId, MachineName, ResidentId};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Serialize, Deserialize)]
struct Receipt {
    output: String,
    ids: Vec<fastctx_types::NoticeId>,
}

fn key(machine: &MachineName, job: &JobId) -> String {
    crate::speech::fixed_id("run", &[machine.key(), job.as_str()]).to_string()
}
pub(crate) fn prepare(node: &Node, resident: &ResidentId) -> io::Result<fastctx_types::layout::ConversationDir> {
    let directory = node.world.conversation(resident);
    let folder = directory.book("run-receipts");
    records::ensure_each(&directory, "run-receipts", move |push| {
        for path in crate::retention::entries(&folder)? {
            if path.extension().is_none_or(|extension| extension != "json")
                || path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            crate::record_migration::file(&path, push, |push| {
                let bytes = fastctx_platform::disk::read(&path)?;
                let _: Receipt = serde_json::from_slice(&bytes)?;
                let key = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| crate::record_migration::errors::invalid("invalid run receipt"))?
                    .to_string();
                push(records::Source::new(key, path.clone(), bytes)?)
            })?;
        }
        Ok(())
    })?;
    crate::inbox::storage::initialize(&directory)?;
    Ok(directory)
}
/// Pair the eventual Taken with the exact completed output. The owner
/// of a cross-machine answer can persist this alongside its return route.
pub(crate) struct Pair {
    key: String,
    receipt: Receipt,
    pub bytes: usize,
}

impl Pair {
    pub(crate) fn install(self, rows: &records::Rows<'_>) -> fastctx_storage::Result<()> {
        rows.put_until(
            "run-receipts",
            &self.key,
            &self.receipt,
            Some(jiff::Timestamp::now() + jiff::SignedDuration::from_hours(30 * 24)),
        )
    }
}

pub(crate) fn pair(node: &Node, owner: &Address, reply: &RunReply) -> io::Result<Option<Pair>> {
    if !node.is_me(&owner.machine) || matches!(reply.state, RunState::Running | RunState::Exited { .. }) {
        return Ok(None);
    }
    let id = crate::inbox::end_id(owner, &reply.machine, &reply.job, None);
    let mut ids = vec![id.clone()];
    if let Ok(identity) = crate::letters::Identity::at(node, &(&reply.machine).into(), id.as_str()) {
        ids.extend(identity.ids().cloned());
    }
    prepare(node, &owner.resident)?;
    let key = key(&reply.machine, &reply.job);
    let receipt = Receipt { output: reply.output.log.clone(), ids };
    let bytes = fastctx_types::json_size(&receipt)? + key.len();
    Ok(Some(Pair { key, receipt, bytes }))
}

pub(crate) fn remember(node: &Node, owner: &Address, reply: &RunReply) -> io::Result<()> {
    let Some(pair) = pair(node, owner, reply)? else { return Ok(()) };
    let directory = node.world.conversation(&owner.resident);
    records::write_at(&directory, fastctx_storage::Priority::Normal, pair.bytes, move |rows| pair.install(rows))
}
pub(crate) fn confirmed(node: &Node, owner: &Address, machine: &MachineName, delivery: &JobDelivery) -> io::Result<()> {
    if !node.is_me(&owner.machine) {
        return Ok(());
    }
    let directory = prepare(node, &owner.resident)?;
    let (machine, delivery) = (machine.clone(), delivery.clone());
    records::write_at(&directory, fastctx_storage::Priority::Interactive, delivery.output.len() + 512, move |rows| {
        confirm_in(rows, &machine, &delivery)
    })
}

pub(crate) fn confirm_in(
    rows: &records::Rows<'_>,
    machine: &MachineName,
    delivery: &JobDelivery,
) -> fastctx_storage::Result<()> {
    let key = key(machine, &delivery.job);
    let Some(receipt) = rows.get::<Receipt>("run-receipts", &key)? else { return Ok(()) };
    if receipt.output != delivery.output {
        return Err(fastctx_storage::Error::new("the run answer receipt refers to another output"));
    }
    for id in receipt.ids {
        if !crate::inbox::storage::delivered(rows, id.as_str())? {
            rows.put("delivery-receipts", id.as_str(), &crate::inbox::storage::Receipt::Answered)?;
        }
    }
    rows.delete("run-receipts", &key)?;
    Ok(())
}
