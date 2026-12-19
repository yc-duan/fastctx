//! A task has its own settings. A conversation receives only its latest
//! checked plan card. Losing the right to read it clears the view.

use crate::Shell;
use fastctx_types::{
    AccountName, Address, HubName,
    background::{Action, Answer, SETTINGS, brief::Publication},
};
use std::sync::atomic::Ordering;
use tauri::ipc::Channel;

#[fastctx_gui_command::command]
pub(crate) async fn codex_task(
    shell: tauri::State<'_, Shell>,
    hub: HubName,
    account: AccountName,
    action: Action,
) -> Result<Answer, String> {
    fastctx_client::background::request(&shell.world(), &hub, &account, action).await.map_err(|e| e.to_string())
}

#[fastctx_gui_command::command]
pub(crate) async fn codex_task_watch(
    shell: tauri::State<'_, Shell>,
    hub: HubName,
    account: AccountName,
    pieces: Channel<crate::watch_delivery::Push>,
) -> Result<u64, String> {
    crate::account_notice::follow(&shell, hub, account, SETTINGS, pieces)
}

#[fastctx_gui_command::command]
pub(crate) async fn plan_brief_watch(
    shell: tauri::State<'_, Shell>,
    hub: HubName,
    account: AccountName,
    owner: Address,
    pieces: Channel<crate::watch_delivery::Push>,
) -> Result<u64, String> {
    let page = shell.page.load(Ordering::Relaxed);
    let world = shell.world();
    let id = shell.next.fetch_add(1, Ordering::Relaxed);
    shell.follow_delivery(
        page,
        id,
        pieces,
        |_: &Option<Publication>| Some("summary".into()),
        move |pieces, _| {
            let (world, hub, account, owner) = (world.clone(), hub.clone(), account.clone(), owner.clone());
            async move {
                let mut again = fastctx_client::Again::default();
                loop {
                    let opened = fastctx_client::background::BriefWatch::open(
                        world.clone(),
                        hub.clone(),
                        account.clone(),
                        owner.clone(),
                    )
                    .await;
                    let error = match opened {
                        Ok(mut watch) => loop {
                            match watch.next().await {
                                Ok(card) => {
                                    again.came();
                                    if pieces.send(card).is_err() {
                                        return;
                                    }
                                }
                                Err(error) => break error,
                            }
                        },
                        Err(error) => error,
                    };
                    if pieces.send(None).is_err() || error.is_refused() {
                        return;
                    }
                    again.broke(error.to_string());
                    again.pause(&world, None).await;
                }
            }
        },
    )?;
    Ok(id)
}
