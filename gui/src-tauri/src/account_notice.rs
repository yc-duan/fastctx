//! Invalidate an account view without streaming record bodies to the page.
//! A fresh listing after a transport gap also invalidates earlier reads.

use crate::Shell;
use crate::port::ipc::Channel;
use fastctx_types::{AccountName, HubName, account_records::Watched};
use std::sync::atomic::Ordering;

#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Piece {
    Reload,
    Changed { key: String, version: u64 },
    Interrupted { error: String, terminal: bool },
}

pub(crate) fn follow(
    shell: &Shell,
    hub: HubName,
    account: AccountName,
    kind: &'static str,
    pieces: Channel<crate::watch_delivery::Push>,
) -> Result<u64, String> {
    let page = shell.page.load(Ordering::Relaxed);
    let id = shell.next.fetch_add(1, Ordering::Relaxed);
    let world = shell.world();
    shell.follow_delivery(
        page,
        id,
        pieces,
        |event| match event {
            Piece::Changed { key, .. } => Some(key.clone()),
            _ => None,
        },
        move |pieces, _| {
            let (world, hub, account) = (world.clone(), hub.clone(), account.clone());
            async move {
                let mut again = fastctx_client::Again::default();
                loop {
                    let opened =
                        world.watch_account_records(Some(hub.clone()), Some(account.clone()), kind.into()).await;
                    let error = match opened {
                        Ok(mut watch) => loop {
                            let piece = match watch.next().await {
                                Ok(Watched::Changed { metadata }) => {
                                    Piece::Changed { key: metadata.key, version: metadata.version }
                                }
                                Ok(Watched::Reload | Watched::Current { .. }) => Piece::Reload,
                                Err(error) => break error,
                            };
                            again.came();
                            if pieces.send(piece).is_err() {
                                return;
                            }
                        },
                        Err(error) => error,
                    };
                    let terminal = error.is_refused();
                    let lost = again.broke(error.to_string());
                    if pieces.send(Piece::Interrupted { error: lost.why, terminal }).is_err() || terminal {
                        return;
                    }
                    again.pause(&world, None).await;
                }
            }
        },
    )?;
    Ok(id)
}
