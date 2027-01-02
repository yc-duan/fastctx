//! Notify only open storage views. The browser receives identities and
//! revisions; files and preferences use the normal account reads.

use crate::Shell;
use crate::port::ipc::Channel;
use fastctx_types::{AccountName, HubName, account_records::Watched, storage};
use serde::Serialize;
use std::sync::atomic::Ordering;

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Change {
    Reload,
    Preferences { version: Option<u64> },
    File { key: String, version: u64, deleted: bool },
    Interrupted { error: String, since: u64 },
}

fn piece(event: Watched, files: bool) -> Change {
    match event {
        Watched::Reload => Change::Reload,
        Watched::Current { .. } if files => Change::Reload,
        Watched::Changed { metadata: m } if files => {
            Change::File { key: m.key, version: m.version, deleted: m.deleted }
        }
        Watched::Changed { metadata: m } => Change::Preferences { version: (!m.deleted).then_some(m.version) },
        Watched::Current { entries } => {
            Change::Preferences { version: entries.iter().find(|m| m.key == storage::KEY).map(|m| m.version) }
        }
    }
}

#[fastctx_gui_command::command]
pub(crate) async fn storage_watch(
    shell: crate::port::State<'_, Shell>,
    hub: HubName,
    account: AccountName,
    files: bool,
    pieces: Channel<crate::watch_delivery::Push>,
) -> Result<u64, String> {
    let page = shell.page.load(Ordering::Relaxed);
    let world = shell.world();
    let id = shell.next.fetch_add(1, Ordering::Relaxed);
    let kind = if files { storage::FILE_KIND } else { storage::KIND };
    shell.follow_delivery(
        page,
        id,
        pieces,
        |change: &Change| match change {
            Change::File { key, .. } => Some(key.clone()),
            Change::Preferences { .. } => Some("storage".into()),
            _ => None,
        },
        move |pieces, _| {
            let (world, hub, account) = (world.clone(), hub.clone(), account.clone());
            async move {
                let mut again = fastctx_client::Again::default();
                loop {
                    let error = match world
                        .watch_account_records(Some(hub.clone()), Some(account.clone()), kind.into())
                        .await
                    {
                        Ok(mut watch) => loop {
                            match watch.next().await {
                                Ok(event) => {
                                    again.came();
                                    if pieces.send(piece(event, files)).is_err() {
                                        return;
                                    }
                                }
                                Err(error) => break error,
                            }
                        },
                        Err(error) => error,
                    };
                    let lost = again.broke(error.to_string());
                    if pieces.send(Change::Interrupted { error: lost.why, since: crate::epoch_ms(lost.since) }).is_err()
                    {
                        return;
                    }
                    again.pause(&world, None).await;
                }
            }
        },
    )?;
    Ok(id)
}
