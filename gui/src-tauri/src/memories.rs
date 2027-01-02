//! The signed-in user's automatic memory and its source collections.
use crate::Shell;
use crate::port::ipc::Channel;
use fastctx_types::{
    AccountName, HubName,
    memories::{Action, Answer, KIND},
};

#[fastctx_gui_command::command]
pub(crate) async fn personal_memories(
    shell: crate::port::State<'_, Shell>,
    hub: String,
    account: String,
    action: Action,
) -> Result<Answer, String> {
    let hub = HubName::try_from(hub).map_err(|e| e.to_string())?;
    let account = AccountName::try_from(account).map_err(|e| e.to_string())?;
    fastctx_client::memories::request(&shell.world(), &hub, &account, action).await.map_err(|e| e.to_string())
}

/// Subscribe before reading. Reopening after a gap always reloads the
/// settings and the selected collection, even if their versions look equal.
#[fastctx_gui_command::command]
pub(crate) async fn memories_watch(
    shell: crate::port::State<'_, Shell>,
    hub: String,
    account: String,
    pieces: Channel<crate::watch_delivery::Push>,
) -> Result<u64, String> {
    let hub = HubName::try_from(hub).map_err(|e| e.to_string())?;
    let account = AccountName::try_from(account).map_err(|e| e.to_string())?;
    crate::account_notice::follow(&shell, hub, account, KIND, pieces)
}
