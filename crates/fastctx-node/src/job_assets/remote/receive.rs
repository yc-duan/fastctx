//! The reader validates the executor and original scope throughout the
//! transfer. A stream interruption leaves an unacknowledged prefix.

use super::{Arc, Header, Link, Node, PIECE, Positions, Receipt, Stream, Transfer, WAIT, store::Archive};
use fastctx_net::link::Feed;
use fastctx_platform::task::blocking;
use sha2::{Digest, Sha256};

pub(super) fn feed(node: Arc<Node>, link: Arc<Link>, transfer: Transfer) -> Feed {
    Box::new(move |stream| {
        Box::pin(async move {
            let result = collect(node.clone(), link, transfer.clone(), stream).await;
            if node.said.changed(
                &transfer.capture.resident,
                "output-receipt",
                result.as_ref().err().map(String::as_str),
            ) && let Err(why) = &result
            {
                node.log.line(format_args!("receiving output of {}: {why}", transfer.capture.job));
            }
            result
        })
    })
}

pub(super) fn release_unmanaged(node: Arc<Node>, link: Arc<Link>, transfer: Transfer) -> Feed {
    Box::new(move |stream| {
        Box::pin(async move {
            let result = release(node.clone(), link, transfer.clone(), stream).await;
            if node.said.changed(
                &transfer.capture.resident,
                "output-receipt",
                result.as_ref().err().map(String::as_str),
            ) && let Err(why) = &result
            {
                node.log.line(format_args!("releasing output of {}: {why}", transfer.capture.job));
            }
            result
        })
    })
}

/// Acknowledge a completed job of an external (`!world_managed`) conversation
/// without transferring bytes or opening an asset archive, so the executor can
/// mark `.collected` and expire its local files under normal retention.
async fn release(node: Arc<Node>, link: Arc<Link>, transfer: Transfer, mut stream: Stream) -> Result<(), String> {
    let size: u64 = tokio::time::timeout(WAIT, stream.hear()).await.map_err(|_| "missing job header")??;
    if size > super::HEADER_LIMIT {
        return Err("the job header is too large".into());
    }
    let header: Header = serde_json::from_slice(&bytes(&mut stream, size).await?).map_err(|e| e.to_string())?;
    validate(&node, &link, &transfer, &header)?;
    if node.residents.about(&transfer.capture.resident).is_none_or(|(about, _)| about.world_managed()) {
        return Err("the conversation is now managed; retrying full output collection".into());
    }
    let capture = &transfer.capture;
    let positions =
        Positions { output: capture.output.size, stderr: header.stderr.as_ref().map_or(0, |value| value.size) };
    stream.say(&positions).await?;
    if !transfer.valid(&node, &link) {
        return Err("output access was withdrawn".into());
    }
    let receipt = Receipt::new(capture, header.stderr);
    stream.say(&receipt).await?;
    let _ = tokio::time::timeout(WAIT, stream.closed()).await;
    Ok(())
}

async fn bytes(stream: &mut Stream, count: u64) -> Result<Vec<u8>, String> {
    let mut result = Vec::with_capacity(count as usize);
    tokio::time::timeout(
        WAIT,
        stream.take(count, |piece| {
            result.extend_from_slice(piece);
            Ok(())
        }),
    )
    .await
    .map_err(|_| "the job output stream stalled")??;
    Ok(result)
}

async fn collect(node: Arc<Node>, link: Arc<Link>, transfer: Transfer, mut stream: Stream) -> Result<(), String> {
    let size: u64 = tokio::time::timeout(WAIT, stream.hear()).await.map_err(|_| "missing job header")??;
    if size > super::HEADER_LIMIT {
        return Err("the job header is too large".into());
    }
    let header: Header = serde_json::from_slice(&bytes(&mut stream, size).await?).map_err(|e| e.to_string())?;
    validate(&node, &link, &transfer, &header)?;
    let capture = &transfer.capture;
    let header = Arc::new(header);
    let (opening, request, details) = (node.clone(), transfer.clone(), header.clone());
    let mut store = blocking(move || Archive::open(&opening, &request, &details)).await?;
    stream.say(&store.positions).await?;
    let resumed = store.positions.output + store.positions.stderr;
    if resumed > 0 {
        fastctx_platform::readings::counter("jobs.output.resumed_bytes").add(resumed);
    }
    let stderr = header.stderr.as_ref().map_or(0, |value| value.size);
    for (part, from, size) in
        [("output", store.positions.output, capture.output.size), ("stderr", store.positions.stderr, stderr)]
    {
        let mut remaining = size.checked_sub(from).ok_or("invalid collection offset")?;
        while remaining > 0 {
            let digest = bytes(&mut stream, 32).await?;
            let chunk = bytes(&mut stream, PIECE.min(remaining)).await?;
            if digest[..] != Sha256::digest(&chunk)[..] {
                return Err("corrupt job output block".into());
            }
            if !transfer.valid(&node, &link) {
                return Err("output access was withdrawn".into());
            }
            remaining -= chunk.len() as u64;
            store = blocking(move || {
                store.write(part, &chunk)?;
                Ok::<_, String>(store)
            })
            .await?;
        }
    }
    let receipt = Receipt::new(capture, header.stderr.clone());
    let (keeping, transport, request) = (node.clone(), link.clone(), transfer.clone());
    blocking(move || store.finish(&keeping, &transport, &request, &header)).await?;
    if !transfer.valid(&node, &link) {
        return Err("output access was withdrawn".into());
    }
    stream.say(&receipt).await?;
    // Keep both directions alive until the sender reads the receipt.
    // The control reply also ends this feed, after the sender commits.
    let _ = tokio::time::timeout(WAIT, stream.closed()).await;
    Ok(())
}

pub(super) fn validate(node: &Node, link: &Link, transfer: &Transfer, header: &Header) -> Result<(), String> {
    let job = &header.job;
    let capture = &transfer.capture;
    if !transfer.valid(node, link)
        || job.id != capture.job
        || job.started_at != capture.started
        || !link.view().same(&job.machine, &transfer.sender.machine)
        || job.end.as_ref().map(|end| end.at) != Some(capture.finished)
        || job.call_id.as_deref() != Some(&capture.call)
        || job.output_ended_at.is_none()
        || job.owner.resident().is_none_or(|a| a.resident != capture.resident || !node.is_me(&a.machine))
        || job.stderr.is_some() != header.stderr.is_some()
        || job.on.as_ref().is_some_and(|on| !on.state.is_empty())
    {
        return Err("job header does not match the accepted terminal facts".into());
    }
    Ok(())
}
