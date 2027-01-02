//! A single IPC response containing a file's metadata and original bytes.
//! The first four bytes are the little-endian length of a UTF-8 JSON
//! FileReadInfo, followed by that JSON and the file bytes. No base64 or
//! second read is needed to keep the metadata and content together.

use crate::port::ipc::Channel;
use fastctx_client::World;
use fastctx_client::file_read::Read;
use fastctx_types::access::Written;
use fastctx_types::file_read::{FileRange, ReadFileRequest};

use crate::held_reads::{ReadProgress, tell};

pub async fn read_binary(
    world: &World,
    machine: Option<Written>,
    path: String,
    progress: Option<Channel<ReadProgress>>,
) -> Result<crate::port::ipc::Response, String> {
    receive(world.read_file(machine, ReadFileRequest { path, range: FileRange::All }), progress, false).await
}

/// In particular a phone cannot open the path in another machine's receipt.
/// Resolve the receipt at the source, just as when saving an original.
#[fastctx_gui_command::command]
pub(crate) async fn read_attachment_media(
    shell: crate::port::State<'_, crate::Shell>,
    attachment: fastctx_types::attachments::AttachmentSource,
    read: Option<String>,
    progress: Option<crate::port::ipc::JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<crate::port::ipc::Response, String> {
    let stream = shell.world().read_attachment(attachment);
    let reading = receive(stream, crate::held_reads::channel(&webview, progress), true);
    shell.held_reads.hold(read, reading).await.unwrap_or_else(|| Err(crate::held_reads::LET_GO.into()))
}

pub(crate) async fn receive(
    mut reading: fastctx_client::Reading,
    progress: Option<Channel<ReadProgress>>,
    media: bool,
) -> Result<crate::port::ipc::Response, String> {
    tell(reading.progress(), progress);
    let mut bytes = Vec::new();
    let mut capacity = 0;
    while let Some(read) = reading.next().await.map_err(|error| error.to_string())? {
        match read {
            // The header, and room for all the file: again from the start
            // when the read starts over.
            Read::Opened(info) => {
                if cfg!(fastctx_editor) && info.length > 64 << 20 {
                    return Err("This file is too large to preview. Use Save As.".into());
                }
                if media
                    && (info.length > 64 * 1024 * 1024
                        || !info
                            .attachment
                            .as_ref()
                            .is_some_and(|a| a.media_type.starts_with("image/") || a.media_type.starts_with("audio/")))
                {
                    return Err("Use Save as to open this attachment outside the viewer".into());
                }
                let header = serde_json::to_vec(&info).map_err(|error| error.to_string())?;
                let header_length = u32::try_from(header.len()).map_err(|error| error.to_string())?;
                let length = usize::try_from(info.length).map_err(|error| error.to_string())?;
                capacity = length
                    .checked_add(header.len())
                    .and_then(|length| length.checked_add(4))
                    .ok_or("The file cannot fit in this process's address space")?;
                bytes = Vec::new();
                bytes.try_reserve_exact(capacity).map_err(|error| error.to_string())?;
                bytes.extend_from_slice(&header_length.to_le_bytes());
                bytes.extend_from_slice(&header);
            }
            Read::Bytes(block) => {
                if block.len() > capacity.saturating_sub(bytes.len()) {
                    return Err("The received bytes exceed the file length".into());
                }
                bytes.extend_from_slice(&block);
            }
        }
    }
    if bytes.len() != capacity {
        return Err("The file's received length differs from its metadata".into());
    }
    Ok(crate::port::ipc::Response::new(bytes))
}
