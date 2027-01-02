//! A shareable snapshot of this device, including when its node is unavailable.

#[fastctx_gui_command::command]
pub(crate) async fn diagnostic_report(
    shell: crate::port::State<'_, crate::Shell>,
) -> Result<serde_json::Value, String> {
    Ok(fastctx_client::diagnostics::report(&shell.world()).await)
}
