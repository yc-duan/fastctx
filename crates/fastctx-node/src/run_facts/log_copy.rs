//! A display copy may stand in for a second transfer only when it
//! reconstructs the original log exactly, including every line ending.

use super::{projections, sql, storage};
use crate::{Node, record_payloads as payloads};
use fastctx_types::{
    MachineName,
    run::Capture,
    run_facts::{DisplayPiece, OutputSpan},
};
use std::io;

pub(crate) fn retained(node: &Node, machine: &MachineName, capture: &Capture) -> io::Result<Option<Vec<u8>>> {
    let (db, scope) = storage::database(&node.world.conversation(&capture.resident))?;
    let spans = db
        .read_background_now(|conn| {
            let tx = conn.unchecked_transaction()?;
            let Some(stored) = sql::head(&tx, &scope, &capture.call)? else { return Ok(None) };
            if stored.unavailable.is_some()
                || stored.facts.job.as_ref() != Some(&capture.job)
                || stored.facts.machine != *machine
            {
                return Ok(None);
            }
            let Some(root) = payloads::root(&tx, &scope, projections::SPANS, &capture.call)? else { return Ok(None) };
            if root.bytes > 192 * 1024 {
                return Ok(None);
            }
            payloads::read(&tx, &scope, &root).map(Some)
        })
        .map_err(io::Error::other)?;
    let Some(spans) = spans else { return Ok(None) };
    let mut bytes = Vec::new();
    for span in sql::decode::<Vec<OutputSpan>>(&spans).map_err(io::Error::other)? {
        let DisplayPiece::Text { text, .. } = span.piece else { return Ok(None) };
        bytes.extend_from_slice(text.as_bytes());
        if bytes.len() as u64 > capture.output.size {
            return Ok(None);
        }
    }
    Ok((bytes.len() as u64 == capture.output.size
        && fastctx_hands::files::content_hash(&bytes) == capture.output.sha256)
        .then_some(bytes))
}
