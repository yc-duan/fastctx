//! A renderer can inspect or change availability for its watched
//! conversation, never submit a model action or access window contents.
use fastctx_types::{
    Call, Reply,
    desktop::{Answer, Control, Issue},
};

#[fastctx_gui_command::command]
pub(crate) async fn conversation_desktop(
    shell: crate::port::State<'_, crate::Shell>,
    id: u64,
    request: Control,
) -> Result<Answer, String> {
    let (world, resident, machine) = shell.watched.of(id).ok_or("the conversation is no longer watched")?;
    if matches!(request, Control::Withdraw { .. } | Control::InUse { .. }) {
        return Err("the desktop session is managed by the node".into());
    }
    let call = Call::Desktop { resident, machine, request };
    let timeout = std::time::Duration::from_secs(20);
    let result = match tokio::time::timeout(timeout, world.call(call)).await {
        Ok(Ok((Reply::Desktop(answer), _))) => Ok(*answer),
        Ok(Ok(_)) => Err("the computer did not confirm the operation".to_string()),
        Ok(Err(fastctx_client::Error::Call(fastctx_client::CallError::Failed(f)))) if f.is_refused() => {
            Ok(Issue::NoAccess.answer())
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("no confirmation from the desktop".to_string()),
    };
    if shell.watched.of(id).is_none() {
        return Err("the conversation closed".into());
    }
    result
}
