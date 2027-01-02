//! Retire only after the receiving device has signed its final decision.
//! A declined packet can never be installed. An accepted packet can never
//! be used to restart the old writer, even across interrupted renames.
use super::*;
use state::{Job, Phase};

#[derive(Serialize, Deserialize)]
struct Retiring {
    originals: BTreeMap<String, files::FileId>,
    rooms: BTreeMap<String, files::FileId>,
    link: Option<PathBuf>,
}

fn backup(input: &Path, operation: &str, name: &str) -> Result<PathBuf> {
    let parent = input.parent().context("a login directory cannot be a filesystem root")?;
    Ok(parent.join(format!(".fastctx-retired-{operation}")).join(name))
}

fn move_inputs(local: &Local, manifest: &Manifest) -> BTreeMap<String, PathBuf> {
    let mut inputs = scope::sources(local, manifest);
    // The read-only risk archive stays beside the original audit ledger.
    inputs.retain(|k, _| k != "archive" && manifest.trees.contains_key(k));
    inputs
}

fn begin(local: &Local, job: &mut Job, ticket: &Ticket, manifest: &Manifest, idle: Idle<'_>) -> Result<()> {
    scope::packet(&job.packet, manifest)?;
    super::outgoing::verify_originals(local, ticket, manifest, idle)?;
    let mut originals = BTreeMap::new();
    for (key, path) in move_inputs(local, manifest) {
        let to = backup(&path, &ticket.operation, &key)?;
        ensure!(!files::present(&to)?, "a backup already exists: {}", to.display());
        let parent = to.parent().context("missing backup parent")?;
        files::directory(parent)?;
        originals.insert(key, files::file_id(&path)?);
    }
    let profile = &manifest.profile;
    let link = fs::symlink_metadata(&profile.dir)?.is_symlink().then(|| fs::read_link(&profile.dir)).transpose()?;
    let rooms = manifest
        .rooms
        .iter()
        .map(|room| {
            let name = room.id.to_string();
            files::file_id(local.world.conversation(&room.id).path()).map(|file| (name, file))
        })
        .collect::<Result<_>>()?;
    files::write(&job.folder(local)?.join("retire.json"), &Retiring { originals, link, rooms })?;
    job.phase = Phase::Retiring;
    job.save(local)
}

fn retire(
    local: &Local,
    stopped: &Stopped,
    job: &Job,
    ticket: &Ticket,
    manifest: &Manifest,
    idle: Idle<'_>,
) -> Result<()> {
    let plan: Retiring = files::read(&job.folder(local)?.join("retire.json"))?;
    let profile = &manifest.profile;
    let inputs = move_inputs(local, manifest);
    ensure!(plan.originals.keys().eq(inputs.keys()), "source backup list changed");
    for (name, path) in &inputs {
        let to = backup(path, &ticket.operation, name)?;
        let current = if files::present(path)? { path } else { &to };
        ensure!(
            files::file_id(current)? == plan.originals[name]
                && files::original(current, None, name)? == manifest.trees[name],
            "a source file changed in {name}; keep the backup offline"
        );
        if name == "home" || name == "assisted" {
            idle(current, profile.agent.as_str(), name == "home" && profile.default)?;
        }
    }
    for room in &manifest.rooms {
        let from = local.world.conversation(&room.id);
        let expected = plan.rooms.get(room.id.as_str()).context("missing source room identity")?;
        if !files::present(from.path())? {
            let archive = records::release::archived(&local.world, room.id.as_str(), &room.records, &stopped.node)?;
            ensure!(
                files::file_id(&archive)? == *expected
                    && Some(files::original(&archive, None, "rooms")?) == room.original,
                "the retired directory of {} changed",
                room.id
            );
            continue;
        }
        ensure!(
            files::file_id(from.path())? == *expected
                && Some(files::original(from.path(), None, "rooms")?) == room.original,
            "a source conversation changed: {}",
            room.id
        );
        records::release::release_locked(
            &local.world,
            room.id.as_str(),
            &room.records,
            &job.packet.join("rooms").join(room.id.as_str()),
            &stopped.node,
        )?;
    }
    if files::present(&profile.real)? {
        profiles::retire(&local.places, profile)?;
    }
    for (name, path) in inputs {
        let to = backup(&path, &ticket.operation, &name)?;
        files::place(&path, &to, plan.originals[&name])?;
    }
    if let Some(link) = plan.link
        && files::present(&profile.dir)?
    {
        ensure!(fs::read_link(&profile.dir)? == link, "the source link changed");
        files::discard(&profile.dir)?;
    }
    Ok(())
}

pub fn finish(operation: &str, file: &Path, idle: Idle<'_>) -> Result<serde_json::Value> {
    let local = Local::here()?;
    let stopped = local.stopped()?;
    let mut job = Job::load(&local, operation)?.context("no matching source operation; run resume first")?;
    let ticket = job.ticket()?;
    ensure!(ticket.source.key == local.key()?.public(), "not the source of this operation");
    let accepted = job.receipt(&files::read(file)?)?;
    let done = if accepted { Phase::Retired } else { Phase::Cancelled };
    if job.phase != done {
        ensure!(state::pending(&local)?.as_deref() == Some(operation), "the source is not fenced by this transfer");
        ensure!(
            job.phase == Phase::Exported || (accepted && job.phase == Phase::Retiring),
            "the receiver's decision conflicts with the local operation"
        );
        if accepted {
            let manifest = manifest(&job.packet, &ticket)?;
            ensure!(manifest.source_root == local.places.root, "the source data root changed");
            if job.phase == Phase::Exported {
                begin(&local, &mut job, &ticket, &manifest, idle)?;
            }
            retire(&local, &stopped, &job, &ticket, &manifest, idle)?;
        }
        job.phase = done;
        job.save(&local)?;
    }
    if state::pending(&local)?.as_deref() == Some(operation) {
        job.unlock(&local)?;
    }
    state::status(Some(operation))
}
