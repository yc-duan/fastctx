//! Selection and merge for an offline login move. The destination's default,
//! installed programs, other logins and folder searches are not imported.
use super::{
    idle, ids,
    kept::{self, Added, AddedHome, Kept, KeptAgent},
};
use crate::homes::same_dir_now;
use anyhow::{Context as _, Result, ensure};
use fastctx_install::apply::{self, Host, Places};
use fastctx_platform::disk as fs;
use fastctx_platform::{Permissions, durable_file::read_bounded, publish};
use fastctx_types::{
    AgentName,
    logins::{Found, LoginId},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Profile {
    pub agent: AgentName,
    pub dir: PathBuf,
    pub real: PathBuf,
    pub default: bool,
    pub id: LoginId,
    pub previous: BTreeSet<LoginId>,
    pub registered: bool,
    selected: KeptAgent,
    idle: Vec<idle::Kept>,
    pub connection: apply::transfer::Integration,
}

fn load<T: serde::de::DeserializeOwned + Default>(file: &Path, limit: u32) -> Result<T> {
    match read_bounded(file, limit) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

fn host(agent: &AgentName) -> Result<Host> {
    super::host(agent.as_str()).map_err(|e| anyhow::anyhow!("{}", e.message))
}

fn selected(world: &Path) -> Result<Kept> {
    let kept: Kept = load(&world.join("agent-scan.json"), 16 << 20)?;
    ensure!(kept.version <= 1, "update Fastctx first: unsupported login list");
    Ok(kept)
}

pub(crate) fn snapshot(places: &Places, agent: &AgentName, home: &Path) -> Result<Profile> {
    let kind = host(agent)?;
    let world = &places.world;
    let mut record = selected(world)?;
    let selected = record.of_mut(agent.as_str());
    let mut matching = selected.workbench.iter().filter(|h| same_dir_now(h, home));
    let dir = matching.next().context("the specified directory is not an open workbench login")?.clone();
    ensure!(matching.next().is_none(), "ambiguous workbench directory");
    let real = fs::canonicalize(&dir)?;
    let places = places.at_home(kind, &dir)?;
    ensure!(apply::status_at(&places, kind, &dir)? == apply::Standing::In, "the login is not connected");
    let connection = apply::transfer::export(&places, kind)?;
    let mut known = ids::transfer_ids(world, agent, &dir)?;
    let registered = !known.is_empty();
    let current = known.iter().find(|(_, current)| *current).or_else(|| (known.len() == 1).then(|| &known[0]));
    let id = match current {
        Some((id, _)) => id.clone(),
        None if known.is_empty() => LoginId::from_bytes(fastctx_net::sign::random()?),
        None => anyhow::bail!("cannot identify the current registration of this login"),
    };
    known.retain(|(old, _)| old != &id);
    let previous = known.into_iter().map(|(old, _)| old).collect();
    let mine = |p: &Path| same_dir_now(p, &dir);
    selected.logins.retain(|row| mine(&row.dir));
    selected.models.retain(|row| mine(&row.dir));
    selected.untitled.retain(|path| mine(path));
    selected.limits.retain(|row| mine(&row.dir));
    selected.programs.clear();
    selected.workbench.clear();
    ensure!(selected.logins.len() <= 1, "ambiguous identity of the selected login");
    let inventory: serde_json::Value =
        serde_json::from_slice(&read_bounded(&world.join("agent-logins.json"), 16 << 20)?)?;
    let listed =
        inventory["logins"][agent.as_str()]["listed"].as_array().context("refresh the login list before moving")?;
    let one = listed
        .iter()
        .find(|row| row["dir"].as_str().is_some_and(|d| mine(Path::new(d))))
        .context("login not in current inventory")?;
    ensure!(one["workbench"] == true && one["integration"] == "in", "the login is not ready");
    let default = one["default"].as_bool().context("missing default login marker")?;
    // Refuse nesting. A directory copy may not carry the other login inside it.
    for (host, other) in inventory["logins"].as_object().context("unreadable inventory")? {
        for row in
            other["listed"].as_array().into_iter().flatten().chain(other["candidates"].as_array().into_iter().flatten())
        {
            let Some(p) = row["dir"].as_str().and_then(|p| fs::canonicalize(p).ok()) else { continue };
            ensure!(p != real || host == agent.as_str(), "another agent is using this same login directory");
            ensure!(
                p == real || (!p.starts_with(&real) && !real.starts_with(&p)),
                "a different login contains this home or is inside it"
            );
        }
    }
    let idle = idle::read(world)?.into_iter().filter(|e| e.agent == *agent && mine(&e.dir)).collect();
    Ok(Profile {
        agent: agent.clone(),
        dir,
        real,
        default,
        id,
        previous,
        registered,
        selected: std::mem::take(selected),
        idle,
        connection,
    })
}

pub(crate) fn check(world: &Path, profile: &Profile, destination: &Path) -> Result<()> {
    ids::receive(world, &profile.agent, &profile.id, destination, false)?;
    let record = selected(world)?;
    let agent = record.of(profile.agent.as_str());
    ensure!(
        !agent.workbench.iter().any(|p| p == destination) && !agent.logins.iter().any(|l| l.dir == destination),
        "the target already knows a login at the destination"
    );
    ensure!(
        !agent.workbench.iter().any(|p| crate::homes::key(p) == crate::homes::key(destination)),
        "a different login uses this destination ledger"
    );
    merge(world, profile, destination, true, false)
}

fn remove(side: &mut KeptAgent, home: &Path) {
    let same = |p: &Path| same_dir_now(home, p);
    side.logins.retain(|v| !same(&v.dir));
    side.limits.retain(|v| !same(&v.dir));
    side.models.retain(|v| !same(&v.dir));
    side.untitled.retain(|v| !same(v));
    side.workbench.retain(|v| !same(v));
}

fn merge(world: &Path, profile: &Profile, home: &Path, install: bool, write: bool) -> Result<()> {
    let prior = selected(world)?;
    let mut record = prior.clone();
    let side = record.of_mut(profile.agent.as_str());
    remove(side, home);
    let homes = world.join("agent-homes.json");
    let mut added: Added = load(&homes, 1 << 20)?;
    added.added.retain(|r| r.agent != profile.agent || !same_dir_now(home, &r.dir));
    let mut idle = idle::read(world)?;
    idle.retain(|r| r.agent != profile.agent || !same_dir_now(home, &r.dir));
    if install {
        if write {
            ids::receive(world, &profile.agent, &profile.id, home, true)?;
        }
        for mut row in profile.selected.logins.clone() {
            row.dir = home.to_owned();
            row.found = Found::Added;
            row.launcher = None;
            row.asked_file = None;
            side.logins.push(row);
        }
        for mut row in profile.selected.limits.clone() {
            row.dir = home.to_owned();
            side.limits.push(row);
        }
        for mut row in profile.selected.models.clone() {
            row.dir = home.to_owned();
            side.models.push(row);
        }
        if !profile.selected.untitled.is_empty() {
            side.untitled.push(home.to_owned());
        }
        side.workbench.push(home.to_owned());
        added.added.push(AddedHome { agent: profile.agent.clone(), dir: home.to_owned() });
        for mut row in profile.idle.clone() {
            row.dir = home.to_owned();
            idle.push(row);
        }
    }
    record.version = 1;
    kept::bounded(&record, &prior)?;
    let scan = serde_json::to_vec(&record)?;
    let chosen = serde_json::to_vec(&added)?;
    ensure!(
        scan.len() <= 16 << 20 && chosen.len() <= 1 << 20 && added.added.len() <= 1024,
        "the combined login list exceeds its bounds"
    );
    idle::validate(&idle)?;
    if !write {
        return Ok(());
    }
    publish(&homes, &chosen, Permissions::Private)?;
    idle::import(world, idle)?;
    publish(&world.join("agent-scan.json"), &scan, Permissions::Private)?;
    // The next reader must not see a listing from before this change.
    match fs::remove_file(world.join("agent-logins.json")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    fastctx_platform::durable_file::sync_directory(world)?;
    Ok(())
}

pub(crate) fn verified(places: &Places, agent: &AgentName, home: &Path, id: &LoginId) -> Result<()> {
    let kind = host(agent)?;
    ensure!(
        fs::canonicalize(home)? == home && apply::status_at(places, kind, home)? == apply::Standing::In,
        "the received integration is unavailable"
    );
    if kind == Host::Claude {
        let mut receiving = places.at_home(kind, home)?;
        receiving.workbench = Some(true);
        let preview = apply::preview(&receiving, kind, true, apply::Edits::Keep)?;
        ensure!(preview.commands.is_empty(), "waiting for Claude Code to confirm the local workbench plugin");
    }
    let ids = ids::transfer_ids(&places.world, agent, home)?;
    ensure!(ids.iter().any(|(actual, current)| actual == id && *current), "the received login id is not active");
    Ok(())
}

pub(crate) fn install(places: &Places, profile: Profile, home: &Path) -> Result<()> {
    merge(&places.world, &profile, home, true, true)?;
    let agent = host(&profile.agent)?;
    let places = places.at_home(agent, home)?;
    apply::transfer::install(&places, agent, profile.connection)?;
    Ok(())
}

pub(crate) fn retire(places: &Places, profile: &Profile) -> Result<()> {
    let agent = host(&profile.agent)?;
    let places = places.at_home(agent, &profile.dir)?;
    merge(&places.world, profile, &profile.dir, false, true)?;
    apply::transfer::retire(&places, agent)?;
    Ok(())
}
