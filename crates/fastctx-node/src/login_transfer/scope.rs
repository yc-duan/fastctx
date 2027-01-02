//! The boundaries of an offline transfer. The operator selects a workbench
//! by its actual directory, not an email, display name or default on the
//! receiving computer.
use super::*;

pub(super) struct Selected {
    pub ticket: Ticket,
    pub manifest: Manifest,
    pub inputs: BTreeMap<String, PathBuf>,
    pub bytes: u64,
    pub retained: retained::Held,
}

pub(super) fn issue(view: &View, profile: &Profile, to: &MachineName, operation: Option<&str>) -> Result<Ticket> {
    let here = view.me().context("no local machine in network view")?;
    let target = view.directory.member(to).context("unknown destination machine")?;
    let owner = here.home.clone().context("no private machine owner")?;
    let opened = view.directory.account(&owner).context("unknown owner")?.opened;
    let mut homes = BTreeSet::from([Some(profile.dir.clone()), Some(profile.real.clone())]);
    if profile.default {
        homes.insert(None);
    }
    let mut grants = BTreeSet::new();
    let selected = |home: &Option<PathBuf>| {
        home.as_deref().map_or(profile.default, |h| crate::homes::same_dir_now(h, &profile.dir))
    };
    for row in &view.directory.assists {
        if row.agent == profile.agent && row.machine == here.name && selected(&row.home) {
            ensure!(row.grant.is_some(), "the hub has not identified an assistance yet");
            homes.insert(row.home.clone());
            grants.extend(row.grants().cloned());
        }
    }
    for row in &view.directory.plans {
        if row.agent == profile.agent && row.machine == here.name && selected(&row.home) {
            homes.insert(row.home.clone());
        }
    }
    let ticket = Ticket {
        operation: match operation {
            Some(id) => id.to_owned(),
            None => fastctx_net::sign::random::<16>()?.iter().map(|v| format!("{v:02x}")).collect(),
        },
        version: env!("CARGO_PKG_VERSION").to_string(),
        hub: view.hub.clone(),
        owner,
        opened,
        source: Endpoint::from(here),
        target: Endpoint::from(target),
        agent: profile.agent.clone(),
        homes,
        grants,
        manifest: Digest([0; 32]),
    };
    ticket.check(&view.hub, &view.directory).map_err(anyhow::Error::msg)?;
    Ok(ticket)
}

pub(super) fn sources(local: &Local, manifest: &Manifest) -> BTreeMap<String, PathBuf> {
    let profile = &manifest.profile;
    let mut paths = BTreeMap::from([("home".into(), profile.real.clone())]);
    if let Some(assisted) = &manifest.assisted {
        paths.insert("assisted".into(), assisted.clone());
    }
    if let Some(path) = &manifest.global {
        paths.insert("global".into(), path.clone());
    }
    paths.insert("usage".into(), ledger(&local.world, &profile.agent, &profile.dir));
    paths.insert("archive".into(), crate::risk::archive::of_login(&local.world, &profile.id));
    paths
}

pub(super) fn idle_home(profile: &Profile, assisted: Option<&Path>, idle: Idle<'_>) -> Result<()> {
    ensure!(fs::canonicalize(&profile.dir)? == profile.real, "the login directory changed");
    idle(&profile.real, profile.agent.as_str(), profile.default)?;
    if let Some(isolated) = assisted {
        idle(&isolated.join("config"), "codex", false)?;
    }
    Ok(())
}

pub(super) fn select(
    local: &Local,
    stopped: &Stopped,
    selection: &Selection,
    idle: Idle<'_>,
    operation: Option<&str>,
) -> Result<Selected> {
    ensure!(
        matches!(selection.agent.as_str(), "codex" | "claude") && selection.home.is_absolute(),
        "select a Claude or Codex workbench with its absolute login path"
    );
    let view = local.view()?;
    if let Some(id) = operation {
        ensure!(valid_operation(id), "invalid managed transfer id");
    }
    quiescent::outbox(&local.world, &view)?;
    let profile = profiles::snapshot(&local.places, &selection.agent, &selection.home)?;
    let ticket = issue(&view, &profile, &selection.to, operation)?;
    files::owned(&profile.real)?;
    ensure!(
        !local.places.root.starts_with(&profile.real)
            && (!profile.real.starts_with(&local.places.root)
                || profile.real.starts_with(local.places.root.join("local-homes"))),
        "a host login must be separate from Fastctx's data"
    );
    let assisted = native::assisted(&local.world, &profile)?;
    let global = native::global(&profile)?;
    idle_home(&profile, assisted.as_deref(), idle)?;
    let signed_in = sign_in::inspect(&profile.agent, &profile.real, global.is_some())?;
    let mut rooms = rooms::select(local, &view, &profile, &ticket)?;
    rooms.sort_by(|a, b| a.id.cmp(&b.id));
    native::inventory(&local.world, &profile, assisted.as_deref(), &mut rooms)?;
    let projects = documents::projects(&local.world, &ticket, &rooms)?;
    documents::settled(local, &ticket, &rooms, &projects)?;
    let db = records::exporting::snapshot(&local.world, &stopped.node)?;
    let risk = crate::risk::transfer::extract(&local.world, &db, &profile)?;
    let (held, retained) = originals::collect(local, &ticket, &view, originals::Pins::Stopped(&db), &mut rooms)?;
    let mut bytes = originals::bytes(&held).saturating_add(retained.bytes());
    for room in &rooms {
        rooms::settled(&local.world, &db, room).with_context(|| format!("checking {}", room.id))?;
        let dir = local.world.conversation(&room.id);
        bytes = bytes.saturating_add(files::bytes(dir.path(), "rooms")?);
    }
    let manifest = Manifest {
        format: FORMAT,
        profile,
        source_root: local.places.root.clone(),
        signed_in,
        assisted,
        global,
        rooms,
        projects,
        held,
        retained: retained.ids(),
        risk,
        trees: BTreeMap::new(),
    };
    let mut inputs = BTreeMap::new();
    for (key, path) in sources(local, &manifest) {
        if matches!(key.as_str(), "usage" | "archive") && !files::present(&path)? {
            continue;
        }
        bytes = bytes.saturating_add(files::bytes(&path, &key)?);
        inputs.insert(key, path);
    }
    Ok(Selected { ticket, manifest, inputs, bytes, retained })
}

pub(super) fn report(ticket: &Ticket, manifest: &Manifest) -> serde_json::Value {
    serde_json::json!({"agent":ticket.agent,"from":ticket.source.name,"to":ticket.target.name,
        "conversations":manifest.rooms.len(),"projects":manifest.projects.len(),
        "archived":manifest.rooms.iter().filter(|r|r.archived).count(),
        "isolated":manifest.rooms.iter().filter(|r|r.isolation).count(),
        "grants":ticket.grants.len(),"earlier_ids":manifest.profile.previous.len(),
        "retained_sources":manifest.retained.len(), "storage_files":manifest.held.len(),"storage_bytes":originals::bytes(&manifest.held),
        "bytes":manifest.trees.values().map(|t|t.bytes).sum::<u64>(),
        "streams":manifest.rooms.iter().map(|r|r.streams.len()).sum::<usize>()})
}

pub(super) fn packet(root: &Path, manifest: &Manifest) -> Result<()> {
    files::private(root)?;
    for key in ["home", "rooms", "streams"] {
        ensure!(manifest.trees.contains_key(key), "missing {key} in manifest");
    }
    ensure!(
        manifest.global.is_some() == manifest.trees.contains_key("global")
            && manifest.assisted.is_some() == manifest.trees.contains_key("assisted"),
        "inconsistent host inventory"
    );
    for (name, expected) in &manifest.trees {
        ensure!(
            matches!(
                name.as_str(),
                "home" | "assisted" | "global" | "usage" | "rooms" | "archive" | "streams" | "originals" | "retained"
            ),
            "unexpected packet member"
        );
        let source = root.join(name);
        ensure!(files::inspect(&source)? == *expected, "the {name} in this transfer is damaged or incomplete");
    }
    let ids: BTreeSet<_> = manifest.rooms.iter().map(|r| r.id.to_string()).collect();
    ensure!(manifest.rooms.len() == ids.len(), "duplicate resident in login");
    let names = fs::read_dir(root.join("rooms"))?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<BTreeSet<_>>>()?;
    ensure!(ids == names, "the conversation directory and list do not agree");
    Ok(())
}
