//! Materialize the complete predecessor stream and referenced objects.
use super::*;
use crate::login_transfer::Headroom;

fn save_object(dir: &Path, library: &Library, hash: &[u8; 32], space: &Headroom<'_>) -> Result<()> {
    let path = object_path(dir, hash);
    if disk::exists(&path)? {
        return Ok(());
    }
    let file = File::create_new(path)?;
    object(library, hash, space.writing(file))?;
    Ok(())
}

/// The caller must settle the unpublished batch before signing the offer.
pub(crate) fn export(
    library: &Library,
    signer: &SecretKey,
    ticket: &Ticket,
    id: &ResidentId,
    dir: &Path,
    space: &Headroom<'_>,
) -> Result<Vec<Stream>> {
    let mut streams = Vec::new();
    let source = signer.public();
    let mut found = None;
    for scope in library.keys_ending(&format!("/{id}"))? {
        if !wire::of_conversation(&scope) || library.hub_of(&scope)?.as_deref() != Some(ticket.hub.as_str()) {
            continue;
        }
        let owned = library.releasable(&scope, source.as_bytes())?;
        if owned.is_empty() {
            continue;
        }
        ensure!(found.replace(scope.clone()).is_none(), "more than one source scope for {id}");
        for head in owned {
            let name = head.stream;
            ensure!(
                !v2::hub_orders(&name) && !name.starts_with("sentinel-runs/"),
                "unexpected writer of {name} in {id}"
            );
            let checkpoint = v2::Release {
                hub: ticket.hub.to_string(),
                scope: scope.clone(),
                stream: name.clone(),
                epoch: head.epoch,
                to: ticket.target.name.to_string(),
                to_key: *ticket.target.key.as_bytes(),
                next: head.next,
                head: head.head,
            };
            let mut output =
                BufWriter::new(space.writing(File::create_new(dir.join(format!("{id}-{}", streams.len())))?));
            let mut chain = [0; 32];
            let mut at = 0;
            while at < head.next {
                let frames = library.export_within(&scope, &name, at, 128, 4 << 20)?;
                ensure!(!frames.is_empty(), "{id}/{name} is missing history at {at}");
                for frame in frames {
                    let header = Header::decode(&frame.header).map_err(anyhow::Error::msg)?;
                    ensure!(
                        header.first == at
                            && header.previous == chain
                            && header.count > 0
                            && header.stream == name
                            && header.scope == scope
                            && DeviceKeys.verify(&header, &frame.header, &frame.signature),
                        "invalid source frame chain for {id}/{name} at {at}"
                    );
                    v2::open(&header, &frame.body).map_err(anyhow::Error::msg)?;
                    for hash in &frame.objects {
                        save_object(dir, library, hash, space)?;
                    }
                    for bytes in [&frame.header, &frame.signature, &frame.body] {
                        output.write_all(&u32::try_from(bytes.len())?.to_le_bytes())?;
                        output.write_all(bytes)?;
                    }
                    at += u64::from(header.count);
                    chain = header.chain();
                }
            }
            ensure!(at == head.next && chain == head.head, "incomplete export of {id}/{name}");
            output.flush()?;
            let signature = signer.sign(Domain::StreamDeparture, &checkpoint.statement());
            streams.push(Stream {
                scope: scope.clone(),
                name,
                release: wire::Release {
                    epoch: head.epoch,
                    to: checkpoint.to,
                    to_key: checkpoint.to_key.into(),
                    next: at,
                    head: chain.into(),
                    signature: signature.to_bytes().to_vec().into(),
                    accepted: None,
                },
            });
        }
    }
    Ok(streams)
}
