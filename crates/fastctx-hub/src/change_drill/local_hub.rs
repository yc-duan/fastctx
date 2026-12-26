//! Builds the hub's local state without binding or starting network workers.
use crate::Hub;
use std::{path::Path, sync::Arc};

pub(super) fn open(dir: &Path) -> anyhow::Result<Arc<Hub>> {
    let log = Arc::new(crate::log::Log::open(&dir.join("probe.log"))?);
    let opened = crate::open(dir, log.clone())?;
    let (switched, _switch) = tokio::sync::oneshot::channel();
    let hub = crate::assemble(dir, opened, log, tokio::runtime::Handle::current(), switched);
    let members = hub.store().book.directory.members.clone();
    for member in members {
        hub.sessions().insert(
            member.name.clone(),
            crate::Session {
                replicated_records: false,
                replica_births: false,
                key: member.key,
                account_records: false,
                record_keys: None,
                skill_files: false,
                conversation_plans: true,
                scratch_locations: false,
                call_details: false,
                generation: 0,
                out: crate::outq::Outq::new(false, false),
                since: member.added,
                peer: "127.0.0.1:1".parse()?,
                through: None,
                direct: false,
                interfaces: Vec::new(),
                paths: None,
                strain: None,
                afoot: true,
                forgets: true,
                forgets_accounts: true,
                purges: false,
                versions: true,
                version_parts: false,
                codex_budgets: false,
                task_handoff: false,
                cancels: true,
                presence: true,
                separate_notes: true,
                number_updates: true,
                numbers: None,
                project_entry: true,
                view_deltas: true,
            },
        );
    }
    Ok(hub)
}
