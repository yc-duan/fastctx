//! Native history belongs to the selected login. Fastctx's event history
//! is not a substitute for an actual Codex thread or Claude transcript.
use super::*;
use fastctx_hosts::claude::{exchange, projects};
use fastctx_types::layout::ConversationDir;

pub(super) fn assisted(world: &WorldDir, profile: &Profile) -> Result<Option<PathBuf>> {
    if profile.agent.as_str() != "codex" {
        return Ok(None);
    }
    let place = world.path().join("codex/assisted");
    if !fs::exists(&place)? {
        return Ok(None);
    }
    let mut result = None;
    for entry in fs::read_dir(place)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let path = entry.path();
        if let Some(owner) = files::optional::<PathBuf>(&path.join("home.json"))?
            && crate::homes::same_dir_now(&profile.dir, &owner)
        {
            ensure!(result.is_none(), "more than one isolated Codex home names this login");
            result = Some(path);
        }
    }
    Ok(result)
}

pub(super) fn destination_assisted(world: &WorldDir, home: &Path) -> PathBuf {
    world.path().join("codex/assisted").join(crate::homes::key(home))
}

pub(super) fn available(places: &Places, agent: &AgentName) -> Result<()> {
    if agent.as_str() == "codex" {
        let mut env: Vec<_> = std::env::vars_os().collect();
        fastctx_hosts::search_path::extend(&mut env);
        let path = env.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v);
        let program =
            fastctx_hosts::codex::launch::discover_for(&places.codex_home, None, path).map_err(anyhow::Error::msg)?;
        ensure!(program.is_some(), "install Codex on this machine first");
    } else {
        ensure!(places.claude.is_some(), "install Claude Code on this machine first");
    }
    Ok(())
}

pub(super) fn global(profile: &Profile) -> Result<Option<PathBuf>> {
    if profile.agent.as_str() != "claude" {
        return Ok(None);
    }
    if let Some(secure) = std::env::var_os("CLAUDE_SECURESTORAGE_CONFIG_DIR") {
        ensure!(
            crate::homes::same_dir_now(&profile.dir, Path::new(&secure)),
            "this login uses a separate secure store; provide an independent login first"
        );
    }
    let user = fastctx_platform::user_home()?;
    if profile.default
        && profile.dir == user.join(".claude")
        && std::env::var_os("CLAUDE_CONFIG_DIR").is_none()
        && !fs::exists(profile.real.join(".config.json"))?
        && fs::exists(user.join(".claude.json"))?
    {
        ensure!(!fs::exists(profile.real.join(".claude.json"))?, "two Claude global state files would collide");
        return Ok(Some(user.join(".claude.json")));
    }
    Ok(None)
}

fn session_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn rollouts(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut paths = BTreeMap::new();
    let mut dirs = vec![root.join("sessions"), root.join("archived_sessions")];
    while let Some(dir) = dirs.pop() {
        if !files::present(&dir)? {
            continue;
        }
        ensure!(fs::symlink_metadata(&dir)?.is_dir(), "unexpected link in native sessions");
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
                continue;
            }
            if !entry.file_type()?.is_file() || entry.metadata()?.len() == 0 {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(stem) = name.strip_suffix(".jsonl").or_else(|| name.strip_suffix(".jsonl.zst")) else {
                continue;
            };
            if let Some(id) = stem.strip_prefix("rollout-").and_then(|s| s.get(s.len().saturating_sub(36)..))
                && id.len() == 36
                && session_name(id)
            {
                ensure!(paths.insert(id.to_owned(), entry.path()).is_none(), "duplicate native thread record: {id}");
            }
        }
    }
    Ok(paths)
}

pub(super) fn inventory(
    world: &WorldDir,
    profile: &Profile,
    isolated: Option<&Path>,
    rooms: &mut [Room],
) -> Result<()> {
    if profile.agent.as_str() == "codex" {
        let own = rollouts(&profile.real)?;
        let other = isolated.map(|dir| rollouts(&dir.join("config"))).transpose()?.unwrap_or_default();
        for room in rooms {
            if let Some(ref session) = room.session {
                let index = if room.isolation { &other } else { &own };
                ensure!(
                    index.contains_key(session),
                    "{} has no native rollout in its {} Codex home",
                    room.id,
                    if room.isolation { "isolated" } else { "own" }
                );
            }
        }
        return Ok(());
    }
    let mut assigned = BTreeSet::new();
    for room in rooms {
        let parent = world.conversation(&room.id).path().join("claude");
        if files::present(&parent)? {
            ensure!(fs::symlink_metadata(&parent)?.is_dir(), "unexpected Claude exchange link");
            for entry in fs::read_dir(parent)? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() {
                    continue;
                }
                let id = entry.file_name().into_string().map_err(|_| anyhow::anyhow!("non-UTF8 Claude exchange"))?;
                ensure!(session_name(&id) && assigned.insert(id.clone()), "conflicting or invalid Claude session");
                let bound: ResidentId = files::read(&entry.path().join("resident.json"))?;
                ensure!(bound == room.id, "the Claude exchange belongs to another resident");
                let linked = exchange::sessions(world.path()).join(&id);
                ensure!(
                    fs::canonicalize(&linked)? == fs::canonicalize(entry.path())?,
                    "{} has a mismatched Claude registration",
                    room.id
                );
                let path = match exchange::transcript(&entry.path())?.filter(|p| fs::is_file(p)) {
                    Some(path) => path,
                    None => projects::record(&profile.real, None, &id)?
                        .with_context(|| format!("{} has a missing Claude transcript for {id}", room.id))?,
                };
                let path = fs::canonicalize(path)?;
                let relative = path.strip_prefix(&profile.real).context("a Claude transcript is in another login")?;
                ensure!(
                    relative.starts_with("projects")
                        && relative.components().count() == 3
                        && relative.file_name().is_some_and(|file| file == format!("{id}.jsonl").as_str())
                        && fs::metadata(&path)?.len() != 0,
                    "invalid Claude transcript for {}",
                    room.id
                );
                room.exchanges.insert(id, relative.to_owned());
            }
        }
        if let Some(session) = &room.session {
            ensure!(room.exchanges.contains_key(session), "{} has no exchange for its current Claude session", room.id);
        }
    }
    Ok(())
}

/// A paginated Codex database can still name an absolute path on the old
/// computer even when the rollout is present here. Let the official host
/// rebuild its local index. The packet retains the unmodified originals.
pub(super) fn rebuild_index(home: &Path) -> Result<()> {
    for entry in fs::read_dir(home)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some((version, end)) = name.strip_prefix("state_").and_then(|s| s.split_once(".sqlite")) else { continue };
        if !version.is_empty()
            && version.bytes().all(|b| b.is_ascii_digit())
            && matches!(end, "" | "-wal" | "-shm" | "-journal")
        {
            ensure!(entry.file_type()?.is_file(), "a native index is not a regular file");
            files::discard(&entry.path())?;
        }
    }
    Ok(())
}

pub(super) fn prepare_claude(world: &WorldDir, home: &Path, staged: &Path, rooms: &[Room]) -> Result<()> {
    let mut folders = BTreeMap::new();
    for room in rooms {
        let directory = ConversationDir::at(&staged.join("rooms").join(room.id.as_str()));
        let about = crate::residents::read_about(&directory)?;
        let places = crate::residents::read_places(&directory, &about)?;
        let cwd = if room.isolation {
            crate::claude::assisting_place::directory(world.path(), home)
        } else {
            world.standing(places.now())
        };
        for (session, rel) in &room.exchanges {
            ensure!(
                session_name(session)
                    && rel.components().count() == 3
                    && rel.starts_with("projects")
                    && rel.components().all(|c| matches!(c, std::path::Component::Normal(_))),
                "invalid native session mapping"
            );
            let exchange = directory.claude_exchange(session);
            let mut registration = exchange::registration(&exchange)?.context("missing Claude session registration")?;
            ensure!(registration.session == *session, "different Claude registration");
            let file = staged.join("home").join(rel);
            ensure!(fs::is_file(&file), "a Claude session file has not arrived");
            let path = if room.session.as_ref() == Some(session) {
                let destination =
                    Path::new("projects").join(projects::slug(cwd.to_str().context("invalid project path")?));
                let source = rel.parent().context("missing project root")?;
                if let Some(existing) = folders.insert(source.to_owned(), destination.clone()) {
                    ensure!(existing == destination, "a native project would split across two locations");
                }
                destination.join(rel.file_name().context("missing transcript name")?)
            } else {
                rel.clone()
            };
            registration.process = None;
            registration.inbox_address = None;
            registration.cwd = Some(cwd.to_string_lossy().into_owned());
            files::write(&exchange.join("session.json"), &registration)?;
            exchange::name_transcript(&exchange, &home.join(path))?;
        }
        if let Some(session) = &room.session {
            // A daemon on another machine must never restore a saved launch
            // configuration with the old workbench's paths.
            files::write(&directory.path().join("host-isolation-source.json"), session)?;
        }
    }
    for (old, new) in &folders {
        if old == new {
            continue;
        }
        let before = staged.join("home").join(old);
        let after = staged.join("home").join(new);
        files::place(&before, &after, files::file_id(&before)?)?;
    }
    for room in rooms {
        for (id, path) in &room.exchanges {
            if let Some(new) = path.parent().and_then(|p| folders.get(p)) {
                let dir = staged.join("rooms").join(room.id.as_str()).join("claude").join(id);
                exchange::name_transcript(
                    &dir,
                    &home.join(new).join(path.file_name().context("a Claude filename was lost")?),
                )?;
            }
        }
    }
    Ok(())
}
