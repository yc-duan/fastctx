//! A direct stream stays on its writers during a login transfer. The
//! destination verifies the full frame chain, including the prefix under a
//! cached window, before asking the hub to change writers.
use super::{
    Assets, Pinning,
    session::{self, DeviceKeys, Trusted},
};
use anyhow::{Context as _, Result, bail, ensure};
use fastctx_content::v2::{self, Header, HubVerifier as _, Library, Verifier as _};
use fastctx_net::{
    link::Link,
    login_transfer::Ticket,
    sign::{Domain, PublicKey, SecretKey, Signature},
};
use fastctx_platform::disk;
use fastctx_types::{
    ResidentId,
    assets::{self as wire, Reply, Request},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub(crate) struct Stream {
    pub scope: String,
    pub name: String,
    pub(crate) release: wire::Release,
}

fn object_path(dir: &Path, hash: &[u8; 32]) -> PathBuf {
    let name = hash.iter().map(|b| format!("{b:02x}")).collect::<String>();
    dir.join("objects").join(name)
}

/// Verify the bytes even on a deduplication hit; a matching size alone
/// cannot prove that the predecessor can be retired.
fn object(library: &Library, hash: &[u8; 32], mut writer: impl Write) -> Result<()> {
    let size = library.size(hash)?.context("missing referenced asset; keep the source")?;
    let mut at = 0;
    let mut digest = Sha256::new();
    while at < size {
        let bytes = library.read(hash, at, v2::READ_BYTES)?;
        ensure!(!bytes.is_empty(), "short read of an asset");
        writer.write_all(&bytes)?;
        at += bytes.len() as u64;
        digest.update(bytes);
    }
    ensure!(at == size && &<[u8; 32]>::from(digest.finalize()) == hash, "damaged asset bytes");
    Ok(())
}

mod export;
mod restore;
pub(crate) use export::export;
use restore::restore;

/// A cold guest room may be installed while its owner is away. This
/// countersigns only the bytes already verified in the private packet.
pub(crate) fn countersign(assets: &Assets, ticket: &Ticket, stream: &Stream) -> Result<wire::Release> {
    let statement = v2::Release {
        hub: ticket.hub.to_string(),
        scope: stream.scope.clone(),
        stream: stream.name.clone(),
        epoch: stream.release.epoch,
        to: ticket.target.name.to_string(),
        to_key: assets.device(),
        next: stream.release.next,
        head: stream.release.head.array().context("invalid checkpoint")?,
    };
    let bytes = statement.statement();
    ticket.source.key.verify(
        Domain::StreamDeparture,
        &bytes,
        &Signature::from_bytes(stream.release.signature.0.as_slice().try_into()?),
    )?;
    let mut release = stream.release.clone();
    release.accepted = Some(assets.device.sign(Domain::StreamArrival, &bytes).to_bytes().to_vec().into());
    Ok(release)
}

/// The response is verified under the pinned hub key, just as for an
/// ordinary offline conversation release.
pub(crate) async fn receive(
    assets: &Assets,
    link: &Arc<Link>,
    ticket: &Ticket,
    stream: &Stream,
    dir: &Path,
    id: &ResidentId,
    index: usize,
) -> Result<()> {
    let (scope, name) = (&stream.scope, &stream.name);
    ensure!(scope.ends_with(&format!("/{id}")) && super::direct::stays(link, scope, name), "unrelated login stream");
    let pin = assets.pinned(&ticket.hub).and_then(|k| k.array()).context("the hub's asset key has not arrived yet")?;
    let key = PublicKey::from_bytes(pin);
    let statement = v2::Release {
        hub: ticket.hub.to_string(),
        scope: scope.clone(),
        stream: name.clone(),
        epoch: stream.release.epoch,
        to: ticket.target.name.to_string(),
        to_key: assets.device(),
        next: stream.release.next,
        head: stream.release.head.array().context("invalid head")?,
    };
    let bytes = statement.statement();
    ticket.source.key.verify(
        Domain::StreamDeparture,
        &bytes,
        &Signature::from_bytes(stream.release.signature.0.as_slice().try_into()?),
    )?;
    let library = assets.library.clone();
    let scope_text = scope.clone();
    let holding = fastctx_platform::task::blocking(move || library.holding(&scope_text))
        .await?
        .context("the destination is not holding the conversation yet")?;
    session::succession(assets, &ticket.hub, link, &key, scope, name).await.map_err(anyhow::Error::msg)?;
    let file = dir.join(format!("{id}-{index}"));
    let dir = dir.to_owned();
    let library = assets.library.clone();
    let done = fastctx_platform::task::blocking(move || -> Result<bool> {
        if let Some(prior) = library.epoch_in_force(&statement.scope, &statement.stream)?
            && prior.epoch > statement.epoch
        {
            ensure!(
                prior.predecessor == Some(statement.epoch)
                    && prior.start == statement.next
                    && prior.follows == statement.head
                    && prior.device == statement.to_key
                    && library.known_last_epoch(&statement.scope, &statement.stream)? == Some(prior.epoch)
                    && library.begin_backfill(&statement.scope, &statement.stream, holding)?.is_none(),
                "the epoch in force is not this transfer"
            );
            return Ok(true);
        }
        restore(&library, &dir, &file, &statement, holding)?;
        Ok(false)
    })
    .await?;
    if done {
        return Ok(());
    }
    let mut release = stream.release.clone();
    release.accepted = Some(assets.device.sign(Domain::StreamArrival, &bytes).to_bytes().to_vec().into());
    let request =
        Request::Takeover { scope: scope.clone(), stream: name.clone(), release: Some(release), adopt: false };
    let Reply::Epoch { descriptor } = session::ask(assets, link, request).await.map_err(anyhow::Error::msg)? else {
        bail!("the hub did not authorize this transfer");
    };
    let signed = v2::Signed { fact: descriptor.fact.0, signature: descriptor.word.0 };
    let pinning = Pinning { assets, hub: &ticket.hub, key };
    ensure!(pinning.verify(&signed.fact, &signed.signature), "the handoff is not signed by this hub");
    let fact = v2::EpochFact::decode(&signed.fact).map_err(anyhow::Error::msg)?;
    ensure!(
        &fact.scope == scope
            && &fact.stream == name
            && fact.device == assets.device()
            && fact.predecessor == Some(stream.release.epoch)
            && fact.start == stream.release.next
            && Some(fact.follows) == stream.release.head.array(),
        "the new epoch does not continue this release"
    );
    let library = assets.library.clone();
    let result = fastctx_platform::task::blocking(move || library.take_over(&fact.scope, signed, &Trusted)).await?;
    ensure!(result == v2::Taken::Opened, "cannot open the new epoch: {result:?}");
    Ok(())
}
