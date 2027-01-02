//! The packet never chooses a destination path. The receiver allocates a
//! private home. All renames are prepared before the first live file is
//! published, and a durable install journal gates startup until the last.
use super::*;
use state::{Job, Phase};

fn read_offer(local: &Local, file: &Path, from: &MachineName) -> Result<(Signed, Ticket)> {
    let offer: Signed = files::read(file)?;
    let ticket = local.verify(&offer, true)?;
    ensure!(ticket.source.name == *from, "the handoff is from another machine");
    Ok((offer, ticket))
}

fn existing(local: &Local, ticket: &Ticket, offer: &Signed) -> Result<Option<Job>> {
    let job = Job::load(local, &ticket.operation)?;
    let pending = state::pending_job(local)?;
    if let Some(active) = &pending {
        ensure!(active.offer == *offer, "finish the existing handoff first");
    }
    if let Some(job) = &job {
        ensure!(job.offer == *offer, "conflicting operation id");
    }
    Ok(job.or(pending))
}

pub fn decline(from: &MachineName, file: &Path) -> Result<serde_json::Value> {
    let local = Local::here()?;
    let _stopped = local.stopped()?;
    let (offer, ticket) = read_offer(&local, file, from)?;
    let mut job =
        existing(&local, &ticket, &offer)?.unwrap_or(Job { offer, packet: file.to_owned(), phase: Phase::Declined });
    ensure!(job.phase == Phase::Declined, "this computer has committed to installing the login; resume it instead");
    job.decide(&local, false)?;
    state::status(Some(&ticket.operation))
}

fn validate(
    local: &Local,
    stopped: &Stopped,
    packet: &Path,
    ticket: &Ticket,
    manifest: &Manifest,
    managed: bool,
) -> Result<()> {
    let profile = &manifest.profile;
    let home = local.home(ticket);
    ticket.check_home(&home).map_err(anyhow::Error::msg)?;
    native::available(&local.places, &ticket.agent)?;
    originals::validate(ticket, manifest, packet)?;
    retained::validate(packet, manifest, ticket)?;
    documents::bind(&local.world, ticket, &manifest.projects, false)?;
    profiles::check(local.world.path(), profile, &home)?;
    apply::moved::conflicts(&local.places.root, &home)?;
    let db = records::exporting::snapshot(&local.world, &stopped.node)?;
    for destination in destinations(local, ticket, manifest)?.values() {
        ensure!(!files::present(destination)?, "refusing to overwrite {}", destination.display());
        let closest = destination.ancestors().skip(1).find(|p| fs::is_there(p)).context("missing target root")?;
        files::owned(closest)?;
        ensure!(fs::canonicalize(closest)? == closest, "a destination directory is a link");
    }
    let taken: BTreeSet<_> = manifest.rooms.iter().filter_map(|r| r.session.as_ref()).collect();
    for kept in local.world.kept()? {
        if !matches!(kept.kind, fastctx_types::layout::Kind::Home(_)) || !files::present(&kept.directory.about())? {
            continue;
        }
        let other = crate::residents::read_about(&kept.directory)?;
        if other.host.agent == profile.agent && other.session.as_ref().is_some_and(|s| taken.contains(s)) {
            bail!("the target already has that native session in {}", other.id);
        }
    }
    for room in &manifest.rooms {
        rooms::check_target(&local.world, &db, room, &packet.join("rooms").join(room.id.as_str()))?;
    }
    crate::risk::transfer::check(&local.world, &db, profile, &manifest.risk)?;
    files::space(local.world.path(), capacity::arrival(manifest, managed, None))?;
    Ok(())
}

fn destinations(local: &Local, ticket: &Ticket, manifest: &Manifest) -> Result<BTreeMap<PathBuf, PathBuf>> {
    let world = &local.world;
    let home = local.home(ticket);
    let mut result = BTreeMap::new();
    result.insert("home".into(), home.clone());
    result.insert("streams".into(), local.operation(&ticket.operation)?.join("streams"));
    if manifest.assisted.is_some() {
        result.insert("assisted".into(), native::destination_assisted(world, &home));
    }
    if manifest.trees.contains_key("originals") {
        result.insert("originals".into(), local.operation(&ticket.operation)?.join("originals"));
    }
    if manifest.trees.contains_key("usage") {
        result.insert("usage".into(), ledger(world, &ticket.agent, &home));
    }
    if manifest.trees.contains_key("archive") {
        result.insert("archive".into(), crate::risk::archive::of_login(world, &manifest.profile.id));
    }
    for id in &manifest.retained {
        result.insert(Path::new("retained").join(id.as_str()), world.conversation(id).path().to_owned());
    }
    for room in &manifest.rooms {
        result.insert(Path::new("rooms").join(room.id.as_str()), world.conversation(&room.id).path().to_owned());
    }
    Ok(result)
}

#[derive(Serialize, Deserialize)]
struct Staged {
    staging: PathBuf,
    entries: BTreeMap<PathBuf, files::FileId>,
}

fn discard_unpublished(local: &Local, job: &Job) -> Result<()> {
    let dir = job.folder(local)?;
    ensure!(
        state::pending(local)?.is_none() && Job::load(local, &job.ticket()?.operation)?.is_none(),
        "an earlier install owns this staging area"
    );
    if files::present(&dir)? {
        files::private(&dir)?;
        fastctx_platform::owned_directory::remove_tree(&dir.join("staging"))?;
        for name in ["integration.json", "placement.json", "manifest.json"] {
            files::discard(&dir.join(name))?;
        }
    }
    Ok(())
}

fn stage(local: &Local, job: &Job, ticket: &Ticket, manifest: &mut Manifest) -> Result<()> {
    let dir = job.folder(local)?;
    files::directory(&local.world.path().join(TRANSFERS))?;
    files::directory(&dir)?;
    let staging = dir.join("staging");
    files::new_dir(&staging)?;
    let batch = fastctx_platform::durable_file::batch::Batch::at(&staging)?;
    for (name, tree) in &manifest.trees {
        let from = job.packet.join(name);
        let to = staging.join(name);
        ensure!(files::copy(&from, &to)? == *tree && files::inspect(&to)? == *tree, "copy of {name} is incomplete");
    }
    let home = local.home(ticket);
    rooms::prepare(&staging, manifest, ticket, &home, &local.key()?)?;
    guests::stage(&staging, manifest, &job.offer)?;
    apply::transfer::prepare(
        &local.places,
        WorldDir::under(&manifest.source_root).path(),
        &staging.join("home"),
        &home,
        &mut manifest.profile.connection,
    )?;
    files::write(&dir.join("integration.json"), &manifest.profile.connection)?;
    if ticket.agent.as_str() == "codex" {
        native::rebuild_index(&staging.join("home"))?;
        if manifest.assisted.is_some() {
            let isolated = staging.join("assisted");
            files::write(&isolated.join("home.json"), &home)?;
            native::rebuild_index(&isolated.join("config"))?;
        }
    } else {
        if manifest.global.is_some() {
            let global = staging.join("global");
            files::place(&global, &staging.join("home/.claude.json"), files::file_id(&global)?)?;
        }
        native::prepare_claude(&local.world, &home, &staging, &manifest.rooms)?;
    }
    let observed = sign_in::inspect(&ticket.agent, &staging.join("home"), false)?;
    ensure!(
        sign_in::same(&manifest.signed_in, &observed),
        "the staged workbench identifies a different provider login"
    );
    let mut entries = BTreeMap::new();
    for name in destinations(local, ticket, manifest)?.into_keys() {
        entries.insert(name.clone(), files::file_id(&staging.join(name))?);
    }
    let raw = fastctx_platform::durable_file::read_bounded(&job.packet.join("manifest.json"), 64 << 20)?;
    fastctx_platform::publish(&dir.join("manifest.json"), &raw, fastctx_platform::Permissions::Private)?;
    super::manifest(&dir, ticket)?;
    batch.settle()?;
    files::write(&dir.join("placement.json"), &Staged { staging, entries })?;
    job.acquire(local)?;
    job.save(local)?;
    Ok(())
}

fn apply(local: &Local, job: &mut Job, ticket: &Ticket, mut manifest: Manifest) -> Result<()> {
    let dir = job.folder(local)?;
    let staged: Staged = files::read(&dir.join("placement.json"))?;
    ensure!(staged.staging == dir.join("staging"), "unexpected staging directory");
    files::private(&staged.staging)?;
    let destinations = destinations(local, ticket, &manifest)?;
    ensure!(destinations.keys().eq(staged.entries.keys()), "incomplete placement journal");
    for (name, to) in destinations {
        let parent = to.parent().context("missing parent")?;
        let relative = parent.strip_prefix(&local.places.root)?;
        let mut base = local.places.root.clone();
        for part in relative {
            base.push(part);
            files::ensure_parent(&base)?;
        }
        files::place(&staged.staging.join(&name), &to, staged.entries[&name])?;
    }
    documents::bind(&local.world, ticket, &manifest.projects, true)?;
    for room in &manifest.rooms {
        rooms::link_exchanges(&local.world, room)?;
    }
    let home = local.home(ticket);
    if !manifest.risk.is_empty() {
        let db = crate::record_database::open(&local.world);
        crate::risk::transfer::install(&local.world, &db, &mut manifest.risk, &home)?;
        db.settle_now(fastctx_storage::Priority::Normal)?;
    }
    manifest.profile.connection = files::read(&dir.join("integration.json"))?;
    profiles::install(&local.places, manifest.profile, &home)?;
    job.phase = Phase::Installed;
    job.save(local)?;
    job.unlock(local)?;
    Ok(())
}

pub fn import(from: &MachineName, packet: &Path, check: bool) -> Result<serde_json::Value> {
    receive(from, packet, check, None)
}

pub(super) fn managed(from: &MachineName, spec: &managed::Bound, packet: &Path) -> Result<serde_json::Value> {
    receive(from, packet, false, Some(spec))
}

fn receive(
    from: &MachineName,
    packet: &Path,
    check: bool,
    automatic: Option<&managed::Bound>,
) -> Result<serde_json::Value> {
    let local = Local::here()?;
    let stopped = local.stopped()?;
    files::private(packet)?;
    ensure!(
        packet.is_absolute()
            && fs::canonicalize(packet)? == packet
            && (!packet.starts_with(&local.places.root)
                || packet.parent() == Some(local.places.root.join("login-packets").as_path())),
        "use the absolute packet path outside Fastctx, not a link"
    );
    let (offer, ticket) = read_offer(&local, &packet.join("offer.json"), from)?;
    if let Some(spec) = automatic {
        spec.check_ticket(&ticket)?;
        ensure!(packet == spec.packet(&local), "the receiver packet changed");
    }
    let earlier = existing(&local, &ticket, &offer)?;
    if let Some(job) = earlier {
        ensure!(job.phase != Phase::Declined, "this handoff was permanently declined");
        if !check {
            return resume_job(&local, job, &ticket);
        }
        return state::status(Some(&ticket.operation));
    }
    let mut manifest = manifest(packet, &ticket)?;
    scope::packet(packet, &manifest)?;
    let mut job = Job { offer, packet: packet.to_owned(), phase: Phase::Installing };
    // Reclaim only this operation's unpublished scratch before counting
    // the free space for another attempt. A check does not remove anything.
    if !check {
        discard_unpublished(&local, &job)?;
    }
    validate(&local, &stopped, packet, &ticket, &manifest, automatic.is_some())?;
    if check {
        let mut report = scope::report(&ticket, &manifest);
        report["operation"] = ticket.operation.clone().into();
        report["home"] = serde_json::to_value(local.home(&ticket))?;
        report["phase"] = "checked".into();
        return Ok(report);
    }
    if let Err(error) = stage(&local, &job, &ticket, &mut manifest) {
        if state::pending(&local)?.is_none() {
            discard_unpublished(&local, &job)?;
        }
        return Err(error);
    }
    apply(&local, &mut job, &ticket, manifest)?;
    state::status(Some(&ticket.operation))
}

fn resume_job(local: &Local, mut job: Job, ticket: &Ticket) -> Result<serde_json::Value> {
    match job.phase {
        Phase::Installing => {
            ensure!(
                state::pending(local)?.as_ref() == Some(&ticket.operation),
                "the receiver's maintenance lock is missing"
            );
            let manifest = manifest(&job.folder(local)?, ticket)?;
            apply(local, &mut job, ticket, manifest)?;
        }
        Phase::Installed | Phase::Accepted => job.unlock(local)?,
        _ => bail!("not an incoming installation"),
    }
    state::status(Some(&ticket.operation))
}

pub fn resume() -> Result<serde_json::Value> {
    let local = Local::here()?;
    let _stopped = local.stopped()?;
    let pending = state::pending_job(&local)?.context("no interrupted offline handoff")?;
    let ticket = pending.ticket()?;
    let job = Job::load(&local, &ticket.operation)?.unwrap_or(pending);
    if job.phase == Phase::Exported {
        local.verify(&job.offer, false)?;
        job.save(&local)?;
        let dir = job.folder(&local)?;
        files::write(&dir.join("offer.json"), &job.offer)?;
        let manifest = manifest(&job.packet, &ticket)?;
        scope::packet(&job.packet, &manifest)?;
        files::write(&job.packet.join("offer.json"), &job.offer)?;
        return state::status(Some(&ticket.operation));
    }
    if matches!(job.phase, Phase::Retiring | Phase::Retired | Phase::Cancelled) {
        bail!("rerun finish with the receiver's receipt");
    }
    local.verify(&job.offer, true)?;
    resume_job(&local, job, &ticket)
}
