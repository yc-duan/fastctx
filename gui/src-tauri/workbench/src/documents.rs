//! The editor receives the original of an attachment by its authorized
//! receipt. It never opens the path recorded on the agent's machine.
use crate::{Shell, binary_reading, held_reads, port};

#[fastctx_gui_command::command]
pub(crate) async fn attachment_document(
    shell: port::State<'_, Shell>,
    attachment: fastctx_types::attachments::AttachmentSource,
    read: Option<String>,
) -> Result<port::ipc::Response, String> {
    let reading = shell.world().read_attachment(attachment);
    let receive = binary_reading::receive(reading, None, false);
    shell.held_reads.hold(read, receive).await.unwrap_or_else(|| Err(held_reads::LET_GO.into()))
}
