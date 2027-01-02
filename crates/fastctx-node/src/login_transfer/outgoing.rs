//! Source side. An offer becomes transferable only after the node is
//! durably fenced. The packet and the original remain separate throughout.
use super::*;
use fastctx_platform::durable_file::sync_directory;
use state::{Job, Phase};

pub fn plan(selection: Selection, idle: Idle<'_>) -> Result<serde_json::Value> {
    let local = Local::here()?;
    let stopped = local.stopped()?;
    ensure!(state::pending(&local)?.is_none(), "finish the pending transfer first");
    let selected = scope::select(&local, &stopped, &selection, idle, None)?;
    let mut report = scope::report(&selected.ticket, &selected.manifest);
    report["source_file_bytes"] = selected.bytes.into();
    report["estimate_only"] = true.into();
    report["note"] = "Excludes database rows and history streams. Export determines the exact size.".into();
    Ok(report)
}

fn location(packet: &Path, local: &Local, inputs: &BTreeMap<String, PathBuf>) -> Result<()> {
    let parent = packet.parent().context("use a new absolute path for the transfer")?;
    files::private(parent)?;
    ensure!(
        packet.is_absolute() && fs::canonicalize(parent)? == parent && packet.file_name().is_some(),
        "choose a new path under a private directory without links"
    );
    ensure!(
        (!parent.starts_with(&local.places.root) || parent == local.places.root.join("login-packets"))
            && !inputs.values().any(|p| parent.starts_with(p)),
        "keep the packet separate from Fastctx and the host"
    );
    ensure!(!files::present(packet)?, "choose an unused output path (an incomplete copy is not a transfer)");
    Ok(())
}

fn copy(local: &Local, stopped: &Stopped, selected: &mut scope::Selected, packet: &Path, idle: Idle<'_>) -> Result<()> {
    let manifest = &mut selected.manifest;
    let ticket = &mut selected.ticket;
    location(packet, local, &selected.inputs)?;
    files::space(packet.parent().context("missing packet parent")?, selected.bytes)?;
    files::new_dir(packet)?;
    let batch = fastctx_platform::durable_file::batch::Batch::at(packet)?;
    let rooms = packet.join("rooms");
    let streams = packet.join("streams");
    files::new_dir(&rooms)?;
    files::new_dir(&streams)?;
    for (name, path) in &selected.inputs {
        let tree = files::original(path, Some(&packet.join(name)), name)?;
        manifest.trees.insert(name.clone(), tree);
    }
    originals::copy(&local.world, packet, manifest)?;
    selected.retained.copy(&local.world, packet, manifest)?;
    let space = Headroom::at(packet);
    let library = crate::assets::Assets::open_stopped(&local.world)?;
    let key = local.key()?;
    for room in &mut manifest.rooms {
        let from = local.world.conversation(&room.id);
        let to = rooms.join(room.id.as_str());
        room.original = Some(files::original(from.path(), Some(&to), "rooms")?);
        room.records = records::exporting::export_locked(
            &local.world,
            room.id.as_str(),
            &to,
            &stopped.node,
            Some(space.database_limit()?),
        )
        .with_context(|| format!("exporting the records of {}", room.id))?
        .1;
        let history = streams.join(room.id.as_str());
        files::unpublished(&history)?;
        files::unpublished(&history.join("objects"))?;
        room.streams = crate::assets::transfer::export(&library, &key, ticket, &room.id, &history, &space)
            .with_context(|| format!("exporting streams of {}", room.id))?;
        room.history = Some(files::inspect(&history)?);
        let seat = ticket.residence(&room.appointment).map_err(anyhow::Error::msg)?;
        ensure!(seat.resident == room.id && room.guest == (seat.account != ticket.owner), "the room changed owners");
        if room.guest {
            ensure!(
                room.streams.iter().all(|s| s.scope == seat.scope),
                "the records of {} have incompatible readers",
                room.id
            );
        }
    }
    for (name, path) in [("rooms", rooms), ("streams", streams)] {
        manifest.trees.insert(name.into(), files::inspect(&path)?);
    }
    let raw = serde_json::to_vec(manifest)?;
    ensure!(raw.len() <= 64 << 20, "transfer manifest exceeds its limit");
    ticket.manifest = Digest(sha256(&raw));
    batch.settle()?;
    fastctx_platform::publish(&packet.join("manifest.json"), &raw, fastctx_platform::Permissions::Private)?;
    sync_directory(packet)?;
    verify_originals(local, ticket, manifest, idle)?;
    Ok(())
}

pub(super) fn verify_originals(local: &Local, ticket: &Ticket, manifest: &Manifest, idle: Idle<'_>) -> Result<()> {
    scope::idle_home(&manifest.profile, manifest.assisted.as_deref(), idle)?;
    let original = &manifest.profile;
    let mut current = profiles::snapshot(&local.places, &original.agent, &original.dir)?;
    if !current.registered && !original.registered {
        current.id = original.id.clone();
    }
    ensure!(
        serde_json::to_value(&current)? == serde_json::to_value(original)?,
        "the selected login's integration or settings changed during transfer"
    );
    originals::check(&local.world, manifest)?;
    documents::settled(local, ticket, &manifest.rooms, &manifest.projects)?;
    for (name, path) in scope::sources(local, manifest) {
        let actual = files::present(&path)?.then(|| files::original(&path, None, &name)).transpose()?;
        ensure!(actual.as_ref() == manifest.trees.get(&name), "the source {name} changed");
    }
    for room in &manifest.rooms {
        let from = local.world.conversation(&room.id);
        ensure!(
            Some(files::original(from.path(), None, "rooms")?) == room.original,
            "{} changed during transfer",
            room.id
        );
    }
    Ok(())
}

pub fn export(selection: Selection, packet: &Path, idle: Idle<'_>) -> Result<serde_json::Value> {
    start(selection, packet, idle, None)
}

pub(super) fn start(
    selection: Selection,
    packet: &Path,
    idle: Idle<'_>,
    operation: Option<&str>,
) -> Result<serde_json::Value> {
    let local = Local::here()?;
    let stopped = local.stopped()?;
    let prior_offer = state::pending_job(&local)?;
    let replay = prior_offer.is_some();
    let job = if let Some(active) = prior_offer {
        let ticket = local.verify(&active.offer, false)?;
        ensure!(
            active.packet == packet
                && ticket.agent == selection.agent
                && ticket.target.name == selection.to
                && ticket.homes.contains(&Some(selection.home)),
            "another transfer is pending"
        );
        let prior = Job::load(&local, &ticket.operation)?.unwrap_or(active);
        ensure!(prior.phase == Phase::Exported, "finish the pending operation instead");
        prior
    } else {
        let mut selected = scope::select(&local, &stopped, &selection, idle, operation)?;
        copy(&local, &stopped, &mut selected, packet, idle)?;
        let inventory = manifest(packet, &selected.ticket)?;
        scope::packet(packet, &inventory)?;
        let offer = Signed::new(&local.key()?, Domain::LoginTransfer, &selected.ticket);
        local.verify(&offer, false)?;
        let job = Job { offer, phase: Phase::Exported, packet: packet.to_owned() };
        job.acquire(&local)?;
        job
    };
    job.save(&local)?;
    let ticket = job.ticket()?;
    let manifest = manifest(packet, &ticket)?;
    if replay {
        scope::packet(packet, &manifest)?;
    }
    // The source journal also holds the offer, so even a lost packet
    // can be declined without signing a replacement.
    files::write(&job.folder(&local)?.join("offer.json"), &job.offer)?;
    files::write(&packet.join("offer.json"), &job.offer)?;
    let mut report = scope::report(&ticket, &manifest);
    report["operation"] = ticket.operation.into();
    report["packet"] = serde_json::to_value(packet)?;
    report["phase"] = serde_json::to_value(job.phase)?;
    Ok(report)
}
