//! A receipt proves more than file placement. It is issued only by the
//! destination node, against its live directory and imported records.
use super::*;
use fastctx_platform::task::blocking;
use state::{Job, Phase};

pub(crate) fn fence(node: &crate::Node) -> Result<()> {
    let root = node.world.path().join(TRANSFERS);
    if !files::present(&root)? {
        return Ok(());
    }
    files::private(&root)?;
    let mut blocked = BTreeSet::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let file = entry.path().join("job.json");
        if !entry.file_type()?.is_dir() || !files::present(&file)? {
            continue;
        }
        let job: Job = files::read(&file)?;
        if job.phase == Phase::Installed {
            let ticket = job.ticket()?;
            ensure!(entry.file_name() == ticket.operation.as_str(), "misplaced login transfer journal");
            blocked.insert(node.root.join("local-homes").join(ticket.leaf()));
        } else if matches!(job.phase, Phase::Declined | Phase::Accepted) {
            // The receipt is the recovery boundary for both manual and
            // automatic transfers. Cleanup never reopens a closed decision.
            if let Err(error) = recover_scratch(&job, &entry.path()) {
                node.log.line(format_args!("reclaiming a decided login transfer: {error:#}"));
            }
        }
    }
    addresses::load(node)?;
    guests::load(node)?;
    *node.logins.transferring.lock() = blocked;
    Ok(())
}

fn recover_scratch(job: &Job, dir: &Path) -> Result<()> {
    let remaining = files::present(&dir.join(guests::CONSUMED))?
        || files::present(&dir.join("manifest.json"))?
        || files::present(&dir.join("staging"))?;
    if remaining && files::present(&dir.join("receipt.json"))? {
        job.cleanup(dir)?;
    }
    Ok(())
}

struct Incoming {
    local: Local,
    job: Job,
    ticket: Ticket,
    dir: PathBuf,
    _guard: FileLock,
}

fn acquire(root: &Path, operation: &str) -> Result<Incoming> {
    let local = Local::here()?;
    ensure!(local.places.root == root, "the operator has a different Fastctx root");
    let dir = local.operation(operation)?;
    files::private(&dir)?;
    let guard = FileLock::try_acquire(&dir.join("activate.lock"))?.context("this login is being activated")?;
    let job = Job::load(&local, operation)?.context("no such transfer")?;
    ensure!(matches!(job.phase, Phase::Installed | Phase::Accepted), "install the login first");
    let ticket = job.ticket()?;
    ensure!(ticket.target.key == local.key()?.public(), "this transfer was sent to a different device");
    Ok(Incoming { local, job, ticket, dir, _guard: guard })
}

async fn confirm_records(node: &Arc<crate::Node>, ticket: &Ticket, rooms: &[Room]) -> Result<()> {
    for room in rooms {
        records::wait(node, &room.id).await.map_err(|e| anyhow::Error::msg(e.message))?;
        let database = node.database.clone();
        let id = room.id.clone();
        let fingerprint = room.records.clone();
        let source = ticket.source.name.clone();
        let complete=blocking(move||database.read_now(|db| {
            Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM node_conversation_arrivals WHERE name=?1 AND fingerprint=?2 AND source_machine=?3)",
                (id.as_str(),fingerprint,source.as_str()),|row|row.get::<_,bool>(0))?)
        })).await?;
        ensure!(complete, "the node has not verified {} yet; check the import status before retrying", room.id);
    }
    Ok(())
}

async fn receive_room(
    node: &Arc<crate::Node>,
    incoming: &Incoming,
    home: &Path,
    link: &Arc<fastctx_net::link::Link>,
    room: &Room,
) -> Result<()> {
    let ticket = &incoming.ticket;
    let assets = node.assets.as_ref().context("asset storage is unavailable")?;
    let (about, _) = node.residents.about(&room.id).with_context(|| format!("{} has not been read yet", room.id))?;
    ensure!(
        about.home.as_deref() == Some(home) && about.host.agent == ticket.agent && about.session == room.session,
        "the loaded resident does not match {}",
        room.id
    );
    let proof = &room.appointment;
    let residence = ticket.residence(proof).map_err(anyhow::Error::msg)?;
    ensure!(
        residence.resident == room.id
            && residence.born_at == about.born_at
            && room.guest == (residence.account != ticket.owner),
        "the address proof does not match {}",
        room.id
    );
    if room.guest {
        guests::receive(node, link, &incoming.job.offer, ticket, room, proof)
            .await
            .with_context(|| format!("transferring guest room {}", room.id))?;
        return Ok(());
    }
    link.receive_resident(incoming.job.offer.clone(), proof.clone(), vec![])
        .await
        .map_err(anyhow::Error::msg)
        .with_context(|| format!("transferring the address of {}", room.id))?;
    crate::record_ownership::received(node, &about, ticket)
        .await
        .map_err(|e| anyhow::Error::msg(e.message))
        .with_context(|| format!("registering the records of {}", room.id))?;
    for (i, stream) in room.streams.iter().enumerate() {
        let placed = crate::timeline::scope_of(node, &room.id).map_err(|e| anyhow::Error::msg(e.message))?;
        ensure!(
            placed.as_ref().is_some_and(|(hub, scope)| hub == &ticket.hub && scope == &stream.scope),
            "the original scope of {} is not available here",
            room.id
        );
        crate::assets::transfer::receive(
            assets,
            link,
            ticket,
            stream,
            &incoming.dir.join("streams").join(room.id.as_str()),
            &room.id,
            i,
        )
        .await
        .with_context(|| format!("receiving {} of {}", stream.name, room.id))?;
    }
    Ok(())
}

async fn claim(
    node: &Arc<crate::Node>,
    incoming: &Incoming,
    manifest: &Manifest,
    progress: &mut (dyn FnMut(usize) -> Result<()> + Send),
) -> Result<()> {
    let ticket = &incoming.ticket;
    let home = incoming.local.home(ticket);
    let link = node.link_of(&ticket.hub).context("not connected to the transfer network")?;
    let view = link.view();
    ensure!(
        link.view_current() && view.login_transfer && view.me == ticket.target.name,
        "wait for the target to connect to an updated hub"
    );
    ticket.check(&view.hub, &view.directory).map_err(anyhow::Error::msg)?;
    drop(view);
    let (verify, agent, installed, identity) =
        (node.clone(), ticket.agent.clone(), home.clone(), manifest.profile.id.clone());
    blocking(move || -> Result<()> {
        let local = Local::here()?;
        ensure!(
            crate::logins::workbench::known(&verify, agent.as_str(), &installed) == Some(true),
            "the received workbench has not registered yet"
        );
        profiles::verified(&local.places, &agent, &installed, &identity)?;
        native::available(&local.places, &agent)
    })
    .await?;
    let location = home.clone();
    let host = ticket.agent.clone();
    let observed = blocking(move || sign_in::inspect(&host, &location, false)).await?;
    ensure!(sign_in::same(&manifest.signed_in, &observed), "the installed login no longer matches the handoff");
    confirm_records(node, ticket, &manifest.rooms).await?;
    originals::receive(node, &link, ticket, manifest, &incoming.dir).await?;
    link.transfer_login(incoming.job.offer.clone(), home.clone()).await.map_err(anyhow::Error::msg)?;
    // Receiving an epoch is ordered within a room. Across rooms hide the
    // round-trip cost with a small fixed window. On error, finish the calls
    // already admitted before dropping the activation lock.
    use futures_util::{StreamExt, stream::FuturesUnordered};
    let mut remaining = manifest.rooms.iter();
    let mut active = FuturesUnordered::new();
    let mut problem = None;
    let mut done = 0;
    loop {
        while problem.is_none() && active.len() < 3 {
            let Some(room) = remaining.next() else { break };
            active.push(receive_room(node, incoming, &home, &link, room));
        }
        let Some(result) = active.next().await else { break };
        match result {
            Ok(()) => {
                done += 1;
                if let Err(e) = progress(done) {
                    problem.get_or_insert(e);
                }
            }
            Err(e) => {
                problem.get_or_insert(e);
            }
        }
    }
    if let Some(error) = problem {
        return Err(error);
    }
    assignments::rebind(&link, ticket, &incoming.job.offer, &home)
        .await
        .map_err(anyhow::Error::msg)
        .context("updating workbench selections")?;
    Ok(())
}

pub(super) async fn accept(
    node: &Arc<crate::Node>,
    id: String,
    progress: &mut (dyn FnMut(usize) -> Result<()> + Send),
) -> Result<()> {
    let root = node.root.clone();
    let mut incoming = blocking(move || acquire(&root, &id)).await?;
    if incoming.job.phase == Phase::Installed {
        let ticket = incoming.ticket.clone();
        let dir = incoming.dir.clone();
        let manifest = blocking(move || manifest(&dir, &ticket)).await?;
        claim(node, &incoming, &manifest, progress).await?;
    }
    let hub = incoming.ticket.hub.clone();
    let home = incoming.local.home(&incoming.ticket);
    blocking(move || incoming.job.decide(&incoming.local, true)).await?;
    if node.logins.transferring.lock().remove(&home) {
        crate::logins::workbench::changed(node);
        if let Some(assets) = &node.assets {
            assets.forget_listing(&hub);
        }
        crate::assets::directory_changed(node, &hub, false);
    }
    Ok(())
}

pub(crate) async fn activate(node: &Arc<crate::Node>, operation: &str) -> Result<(), String> {
    accept(node, operation.to_owned(), &mut |_| Ok(())).await.map_err(|e| format!("{e:#}"))
}
