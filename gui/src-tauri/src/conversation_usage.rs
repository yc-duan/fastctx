//! Only an active conversation watch can request its usage. The node or
//! verified full replica computes the report; no transcript crosses IPC.

use fastctx_types::timeline_pages::{TimelineAsk, TimelineTold};
use fastctx_types::timeline_usage::{Query, Reading};
use std::time::Duration;

#[fastctx_gui_command::command]
pub(crate) async fn conversation_usage(
    shell: crate::port::State<'_, crate::Shell>,
    id: u64,
    query: Query,
) -> Result<Reading, String> {
    let (world, resident, machine) = shell.watched.of(id).ok_or("the conversation is no longer watched")?;
    let call = world.timeline(machine, TimelineAsk::Usage { resident, query });
    let result = tokio::time::timeout(Duration::from_secs(25), call)
        .await
        .map_err(|_| "reading conversation usage timed out")?;
    if shell.watched.of(id).is_none() {
        return Err("the conversation closed while reading its usage".into());
    }
    match result {
        Ok(TimelineTold::Usage { reading }) => Ok(reading),
        Err(fastctx_client::Error::Call(fastctx_client::CallError::Failed(failure)))
            if failure.code == Some(fastctx_types::ipc::FailureCode::Unsupported) =>
        {
            Ok(Reading::Unsupported)
        }
        Err(error) => Err(error.to_string()),
        _ => Err("the node did not return conversation usage".into()),
    }
}
