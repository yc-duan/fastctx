use fastctx_panel::replica_search::{Reply, Request};

#[fastctx_gui_command::command]
pub(crate) async fn conversation_search(
    shell: crate::port::State<'_, crate::Shell>,
    id: u64,
    request: Request,
) -> Result<Reply, String> {
    let reader = shell.readers.get(id).ok_or("the conversation is no longer watched")?;
    reader.searches.request(reader.clone(), request).await
}
