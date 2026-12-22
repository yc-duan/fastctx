//! Claude conversations go on with the models their login offers
//! (`world-gui.md`, 对话): when those who hold the login take out the model
//! a conversation was on, it moves to the one the login starts on. The
//! choice is kept where a turn reads it as it starts (the session's
//! `selection.json`, and the options it is started again with), so a
//! running conversation takes it from its next turn and a sleeping one is
//! not woken for it. What its mod still holds in memory meanwhile cannot
//! bring the old one back: every model control names the model it goes on
//! with (`control::chosen`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use fastctx_hosts::claude::control as files;
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::residents::About;
use serde_json::{Value, json};

use crate::Node;
use crate::logins::models::Offering;

/// One following at a time, each reading the lists as they then stand, so
/// that one begun earlier never writes back a model a later change took out.
static FOLLOWING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

/// Moves the conversations of the Claude Code login `dir` here off the
/// models it no longer offers, in the background.
pub(crate) fn follow(node: &Arc<Node>, dir: PathBuf, removed: Vec<String>) {
    let node = node.clone();
    fastctx_platform::task::spawn(async move {
        let _following = FOLLOWING.lock().await;
        if let Err(error) = settle(&node, &dir, &removed).await {
            node.log.line(format_args!(
                "moving the conversations of {} off models it no longer offers: {}",
                dir.display(),
                error.message
            ));
        }
    });
}

/// The model a Claude conversation goes on with as its choices stand: its
/// own choice through the World, else the one it was started with, else the
/// one its host last reported; none when its host alone decides.
pub(crate) async fn current(node: &Arc<Node>, resident: &ResidentId, about: &About) -> Result<Option<String>, Failure> {
    let selected = match &about.session {
        Some(session) => files::read::<Value>(&files::directory(node.world.path(), session).join("selection.json"))
            .map_err(|error| Failure::new(error.to_string()))?,
        None => None,
    };
    let initial = crate::session_options::load(node, resident).await?;
    Ok(selected
        .as_ref()
        .and_then(|value| value["model"].as_str())
        .map(str::to_owned)
        .or(initial.model)
        .or_else(|| about.model.clone()))
}

async fn settle(node: &Arc<Node>, dir: &Path, removed: &[String]) -> Result<(), Failure> {
    let offering = Offering::of(node, Some(dir))?;
    let default = crate::logins::Context::of(node)?.claude_default;
    let conversations: Vec<(ResidentId, About)> = node
        .residents
        .everyone()
        .filter(|one| one.removed.is_none() && one.about.host.agent.as_str() == "claude")
        .filter(|one| crate::homes::same_dir(one.about.home.as_deref().unwrap_or(&default), dir))
        .map(|one| (one.id, one.about))
        .collect();
    for (id, about) in conversations {
        if let Err(error) = settle_one(node, &offering, &id, &about, removed).await {
            node.log.line(format_args!("moving {id} off a model its login no longer offers: {}", error.message));
        }
    }
    Ok(())
}

async fn settle_one(
    node: &Arc<Node>,
    offering: &Offering,
    id: &ResidentId,
    about: &About,
    removed: &[String],
) -> Result<(), Failure> {
    let Some(current) = current(node, id, about).await? else { return Ok(()) };
    if !removed.contains(&current) || offering.offers(&current) {
        return Ok(());
    }
    let profile = crate::profile::session::get(node, &about.acting);
    let next = offering.starting(profile.claude.get("model").and_then(Value::as_str))?;
    let failure = |error: std::io::Error| Failure::new(error.to_string());
    let directory = about.session.as_ref().map(|session| files::directory(node.world.path(), session));
    if let Some(directory) = directory.filter(|directory| fastctx_platform::disk::is_dir(directory)) {
        // As choosing a model there does: the effort named for the old one
        // and the engine's own route are dropped.
        let path = directory.join("selection.json");
        let mut selection =
            files::read::<Value>(&path).map_err(failure)?.filter(Value::is_object).unwrap_or_else(|| json!({}));
        selection["model"] = next.clone().into();
        if let Some(fields) = selection.as_object_mut() {
            fields.remove("effort");
        }
        let bytes = serde_json::to_vec(&selection).map_err(|error| Failure::new(error.to_string()))?;
        fastctx_platform::publish(&path, &bytes, fastctx_platform::Permissions::Private).map_err(failure)?;
        fastctx_platform::publish(&directory.join("routing.json"), b"null", fastctx_platform::Permissions::Private)
            .map_err(failure)?;
    }
    crate::session_options::set_model(node, id, next.clone(), None).await?;
    node.log.line(format_args!("{id} moves from {current}, which its login no longer offers, to {next}"));
    Ok(())
}
