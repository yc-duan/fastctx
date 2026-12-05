//! The account's Claude subagents as files under `~/.fastctx/agents/`, each
//! `<name>.md` (`fastctx_types::profile::agent_file`): the profile's own, or
//! this release's defaults where it set none. What changed in the folder is
//! taken in as one change of the subagents, every file at once; a field a
//! subagent may not have is left out and said, and the file is written back
//! as the profile keeps it.

use super::disk::{self, Found};
use super::{Comes, Here, comes, untouched};
use crate::user_files::Place;
use fastctx_types::profile::{Subagents, agent_file};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The file of the subagent `agent`.
fn file_of(agent: &Map<String, Value>) -> Option<String> {
    agent.get("name").and_then(Value::as_str).map(|name| format!("{name}.md"))
}

/// The subagents `subagents` written as their files, by file name.
fn texts(subagents: &Subagents) -> BTreeMap<String, String> {
    subagents.agents.iter().filter_map(|agent| Some((file_of(agent)?, agent_file::text_of(agent)))).collect()
}

/// Takes in what changed in the folder, then brings each file to the
/// subagent the profile has.
pub(super) async fn pass(here: &Here<'_>, place: &Place) -> Result<(), String> {
    let dir = place.dir("agents");
    let state = disk::State::at(place.state("agents"));
    let mut written = state.load().await?;
    // The folder gone whole is written again, nothing taken from it.
    let found = disk::listing(&dir).await?;
    if let Some(found) = &found {
        take_in(here, &dir, found, &mut written).await?;
        state.save(&written).await?;
    }
    write_out(here, &dir, found.is_some(), &mut written).await?;
    state.save(&written).await
}

async fn take_in(
    here: &Here<'_>,
    dir: &std::path::Path,
    found: &BTreeMap<String, Found>,
    written: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for (name, found) in found {
        if let Found::Unread(why) = found {
            here.said_once(&dir.join(name), &format!("not taken in: {why}"));
        }
    }
    let changes: Vec<(String, Option<String>)> =
        super::changed(found, written).map(|(name, text)| (name.to_string(), text.map(str::to_string))).collect();
    if changes.is_empty() {
        return Ok(());
    }
    let profile = here.profile()?;
    let before = profile.subagents.clone().unwrap_or_default();
    let records = texts(&before);
    let mut next = before.clone();
    // What each file comes to: taken, as found (none: taken away) with what
    // of it was left out; or kept aside and written over.
    let mut taken: Vec<(String, Option<String>, Vec<String>)> = Vec::new();
    let mut apart: Vec<(String, Option<String>, String)> = Vec::new();
    for (name, local) in changes {
        let file = dir.join(&name);
        let stem = name.trim_end_matches(".md");
        if !agent_file::name_ok(stem) {
            here.said_once(&file, "not taken in: a subagent's file is named for it, in ASCII letters, digits, _ and -");
            continue;
        }
        if here.shared {
            apart.push((name, local, "a machine shared whole takes no change in".into()));
            continue;
        }
        match comes(written.get(&name).map(String::as_str), records.get(&name).map(String::as_str), local.as_deref()) {
            Comes::Already => {
                match local {
                    Some(local) => written.insert(name, local),
                    None => written.remove(&name),
                };
            }
            Comes::Take(Some(text)) => match agent_file::agent_of(stem, &text) {
                Ok((agent, left)) => {
                    match next.agents.iter_mut().find(|one| one.get("name").and_then(Value::as_str) == Some(stem)) {
                        Some(one) => *one = agent,
                        None => next.agents.push(agent),
                    }
                    taken.push((name, local, left));
                }
                Err(why) => apart.push((name, local, format!("not a subagent as written: {why}"))),
            },
            Comes::Take(None) => {
                next.agents.retain(|one| one.get("name").and_then(Value::as_str) != Some(stem));
                taken.push((name, None, Vec::new()));
            }
            Comes::Apart => apart.push((name, local, "changed here and elsewhere at once".into())),
        }
    }
    if next != before {
        if let Err(why) = next.validate() {
            for (name, local, _) in taken.drain(..) {
                apart.push((name, local, format!("not taken: {why}")));
            }
        } else {
            match here.link.profile_subagents_set(here.account, profile.version, next).await {
                Ok(_) => {
                    for (name, local, left) in taken {
                        let file = dir.join(&name);
                        here.unsay(&file);
                        let said = if left.is_empty() {
                            "taken in as the subagents' next version".to_string()
                        } else {
                            format!(
                                "taken in as the subagents' next version, leaving out what it may not have: {}",
                                left.join("; ")
                            )
                        };
                        here.tell(&file, &said);
                        // As found, so the file is brought to what the
                        // profile keeps (`write_out`).
                        match local {
                            Some(local) => written.insert(name, local),
                            None => written.remove(&name),
                        };
                    }
                }
                Err(why) => {
                    here.node.log.line(format_args!("{}: subagents taken in later: {why}", dir.display()));
                    return Ok(());
                }
            }
        }
    }
    for (name, local, why) in apart {
        let file = dir.join(&name);
        let kept = local.as_deref().map(|text| here.keep(&file, text.as_bytes())).unwrap_or_default();
        here.tell(&file, &format!("{why}; {kept}, and the folder holds the profile's subagents again"));
        // Written over below, as what was found.
        match local {
            Some(local) => written.insert(name, local),
            None => written.remove(&name),
        };
    }
    Ok(())
}

/// Brings each file to the subagent the profile has, over what was written
/// or taken; a subagent the profile no longer has takes its file away.
async fn write_out(
    here: &Here<'_>,
    dir: &std::path::Path,
    whole: bool,
    written: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let records = texts(&here.profile()?.subagents.unwrap_or_default());
    let names: std::collections::BTreeSet<String> = records.keys().chain(written.keys()).cloned().collect();
    for name in names {
        let file = dir.join(&name);
        let record = records.get(&name).map(String::as_str);
        let base = written.get(&name).cloned();
        let holds = disk::read(&file).await?;
        if let Found::Unread(_) = holds {
            continue;
        }
        let holds = holds.text().map(str::to_string);
        if holds.as_deref() == record {
            match record {
                Some(record) if base.as_deref() != Some(record) => written.insert(name.clone(), record.to_string()),
                None => written.remove(&name),
                Some(_) => None,
            };
            continue;
        }
        if !untouched(holds.as_deref(), base.as_deref(), whole) {
            continue;
        }
        let displaced = disk::bring(&file, record, holds.as_deref()).await?;
        match record {
            Some(record) => written.insert(name.clone(), record.to_string()),
            None => written.remove(&name),
        };
        if let Some(bytes) = displaced {
            let kept = here.keep(&file, &bytes);
            here.tell(&file, &format!("written over just as another program saved it; {kept}"));
        }
    }
    Ok(())
}
