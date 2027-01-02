//! An assisted room crosses without giving its new machine permission to
//! act for the opener. The old writer's chain is fully present and the hub
//! appoints its successor now. The machine opens the chain for normal use
//! only when this account actually uses an agent there. The private packet
//! is then unnecessary, even if the original computer has left the network.
use super::*;
use crate::assets::transfer;
use fastctx_net::link::Link;
use fastctx_platform::task::blocking;

const PENDING_HISTORY: &str = "login-incoming";
pub(super) const CONSUMED: &str = "consumed";

#[derive(Serialize, Deserialize)]
struct Incoming {
    offer: Signed,
    proof: Signed,
    history: files::Tree,
    streams: Vec<transfer::Stream>,
}

pub(super) fn stage(staging: &Path, manifest: &Manifest, offer: &Signed) -> Result<()> {
    for room in &manifest.rooms {
        if !room.guest {
            continue;
        }
        let proof = &room.appointment;
        if room.streams.is_empty() {
            continue;
        }
        let packet = staging.join("rooms").join(room.id.as_str()).join(PENDING_HISTORY);
        let from = staging.join("streams").join(room.id.as_str());
        files::new_dir(&packet)?;
        let record = Incoming {
            offer: offer.clone(),
            proof: proof.clone(),
            history: room.history.clone().context("missing guest checkpoint")?,
            streams: room.streams.clone(),
        };
        files::place(&from, &packet.join("data"), files::file_id(&from)?)?;
        files::write(&packet.join("entry.json"), &record)?;
    }
    Ok(())
}

fn entry(world: &WorldDir, id: &ResidentId) -> PathBuf {
    world.conversation(id).path().join(PENDING_HISTORY)
}

pub(super) fn load(node: &crate::Node) -> Result<()> {
    let mut copies = BTreeMap::new();
    for kept in node.world.kept()? {
        let fastctx_types::layout::Kind::Home(id) = kept.kind else { continue };
        let dir = entry(&node.world, &id);
        if !files::present(&dir)? {
            continue;
        }
        let record: Incoming = files::read(&dir.join("entry.json"))?;
        let ticket: Ticket = record.offer.claim()?;
        let room = ticket.residence(&record.proof).map_err(anyhow::Error::msg)?;
        ensure!(id == room.resident, "the guest record is in a different room");
        copies.insert(room.scope, id);
    }
    *node.logins.arrivals.lock() = copies;
    Ok(())
}

fn verify(dir: &Path, job: &Signed, proof: &Signed, room: &Room) -> Result<()> {
    let held: Incoming = files::read(&dir.join("entry.json"))?;
    ensure!(
        &held.offer == job
            && &held.proof == proof
            && Some(&held.history) == room.history.as_ref()
            && held.streams == room.streams
            && files::inspect(&dir.join("data"))? == held.history,
        "guest checkpoint changed for {}",
        room.id
    );
    Ok(())
}

pub(super) async fn receive(
    node: &Arc<crate::Node>,
    link: &Arc<Link>,
    offer: &Signed,
    ticket: &Ticket,
    room: &Room,
    proof: &Signed,
) -> Result<()> {
    let assets = node.assets.as_ref().context("the asset library is unavailable")?;
    let guest = ticket.residence(proof).map_err(anyhow::Error::msg)?;
    ensure!(room.id == guest.resident && room.streams.iter().all(|s| s.scope == guest.scope), "unrelated guest stream");
    if !room.streams.is_empty() {
        let (dir, offer, proof, room) = (entry(&node.world, &room.id), offer.clone(), proof.clone(), room.clone());
        blocking(move || verify(&dir, &offer, &proof, &room)).await?;
    }
    let mut streams = vec![];
    for s in &room.streams {
        streams.push((s.name.clone(), transfer::countersign(assets, ticket, s)?));
    }
    link.receive_resident(offer.clone(), proof.clone(), streams).await.map_err(anyhow::Error::msg)?;
    Ok(())
}

/// Called by the normal scope driver under the per-scope turn lock. A
/// failure keeps the original files and retries from the last verified
/// frame. No lookup or connection to the old device is made.
pub(crate) async fn restore(node: &Arc<crate::Node>, link: &Arc<Link>, scope: &str) -> Result<()> {
    let Some(id) = node.logins.arrivals.lock().get(scope).cloned() else { return Ok(()) };
    let Some((about, _)) = node.residents.about(&id) else { return Ok(()) };
    if about.home.as_ref().is_some_and(|h| node.logins.transferring.lock().contains(h)) {
        return Ok(());
    }
    let dir = entry(&node.world, &id);
    let path = dir.clone();
    let (ticket, guest, streams) = blocking(move || -> Result<_> {
        let record: Incoming = files::read(&path.join("entry.json"))?;
        let ticket: Ticket = record.offer.claim()?;
        record.offer.verified(&ticket.source.key, Domain::LoginTransfer)?;
        let guest = ticket.residence(&record.proof).map_err(anyhow::Error::msg)?;
        ensure!(files::inspect(&path.join("data"))? == record.history, "the guest history checkpoint changed");
        Ok((ticket, guest, record.streams))
    })
    .await?;
    let assets = node.assets.as_ref().context("missing asset library")?;
    let view = link.view();
    ensure!(
        guest.resident == id
            && guest.scope == scope
            && &ticket.hub == link.hub()
            && ticket.target.key.as_bytes() == &assets.device()
            && view.account(&guest.account).is_some_and(|a| a.opened == guest.opened)
            && view.may_act_for(&guest.account, &view.me),
        "no current permission to open this transferred conversation"
    );
    for (index, stream) in streams.iter().enumerate() {
        transfer::receive(assets, link, &ticket, stream, &dir.join("data"), &id, index).await?;
    }
    let job = node.world.path().join(TRANSFERS).join(&ticket.operation);
    let name = id.clone();
    let log = node.clone();
    blocking(move || -> Result<()> {
        // Keep the deletion restartable even if only a few objects were
        // removed. The next startup reclaims this receipt's consumed tree.
        ensure!(valid_operation(&ticket.operation), "invalid guest handoff");
        files::private(&job)?;
        let consumed = job.join(CONSUMED);
        files::directory(&consumed)?;
        let moved = consumed.join(name.as_str());
        files::place(&dir, &moved, files::file_id(&dir)?)?;
        if let Err(error) = fastctx_platform::owned_directory::delete(&moved) {
            log.log.line(format_args!("reclaiming {name}'s imported history: {error}"));
        }
        Ok(())
    })
    .await?;
    node.logins.arrivals.lock().remove(scope);
    crate::timeline::described(node, &id);
    Ok(())
}
