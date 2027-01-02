use fastctx_panel::{
    replica::{From, Part},
    replica_reads::whole,
};
use serde_json::value::RawValue;

/// The part of the timeline read from `from`; none when the timeline was
/// made anew since the page asked, which is told the page by itself.
#[fastctx_gui_command::command]
pub(crate) async fn conversation_page(
    shell: crate::port::State<'_, crate::Shell>,
    id: u64,
    generation: u64,
    from: From,
) -> Result<Option<Part>, String> {
    let reader = shell.readers.get(id).ok_or("the conversation is no longer watched")?;
    if reader.generation() != generation {
        return Ok(None);
    }
    let read = reader.read(from).await.map_err(|error| error.to_string())?;
    Ok((read.part.generation == generation).then_some(read.part))
}

/// An event opened whole, and the object it was kept as.
#[derive(serde::Serialize)]
pub(crate) struct Expanded {
    object: String,
    event: Box<RawValue>,
}

/// Reads the event kept whole as `object`, of `bytes` bytes, as a page
/// named it.
#[fastctx_gui_command::command]
pub(crate) async fn conversation_object(
    shell: crate::port::State<'_, crate::Shell>,
    id: u64,
    object: String,
    bytes: u64,
) -> Result<Expanded, String> {
    let reader = shell.readers.get(id).ok_or("the conversation is no longer watched")?;
    let event = whole(&reader, &object, bytes).await?;
    Ok(Expanded { object, event })
}
