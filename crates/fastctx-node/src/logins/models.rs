//! Model choices for a Claude login. A session supplies its own family
//! restrictions. Startup uses the newest observations for the same login.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastctx_hosts::claude::models as table;
use fastctx_types::AgentName;
use fastctx_types::agents::{AgentHome, HomeFound};
use fastctx_types::ipc::Failure;
use fastctx_types::logins::models::{ModelChange, ModelEdits};
use fastctx_types::session::control::ModelOffer;
use jiff::Timestamp;

use super::kept::{self, Kept, KeptModels};
use crate::Node;

/// What those who hold the machine changed in the models of the login `dir`.
pub(super) fn edits(kept: &Kept, dir: &Path) -> ModelEdits {
    kept.claude
        .models
        .iter()
        .find(|kept| crate::homes::same_dir(&kept.dir, dir))
        .map(|kept| kept.edits.clone())
        .unwrap_or_default()
}

/// The aliases the newest session of the login `dir` saw it offer, among
/// `readings` (`exchange::aliases`); none before a session ran there.
pub(super) fn aliases(
    readings: &[(PathBuf, Timestamp, Vec<String>)],
    homes: &[AgentHome],
    dir: &Path,
) -> Option<Vec<String>> {
    readings
        .iter()
        .find(|(transcript, _, _)| {
            super::owner(homes, transcript).is_some_and(|home| crate::homes::same_dir(home, dir))
        })
        .map(|(_, _, aliases)| aliases.clone())
}

pub(crate) struct Offering {
    pub rows: Vec<ModelOffer>,
}

fn latest(node: &Node, context: &super::Context, kept: &Kept, dir: &Path) -> Result<Option<Vec<String>>, Failure> {
    let homes: Vec<AgentHome> = super::dirs(node, context, kept, "claude")?
        .into_iter()
        .map(|(dir, _)| AgentHome { dir, found: HomeFound::Added })
        .collect();
    let readings = fastctx_hosts::claude::exchange::aliases(node.world.path());
    Ok(aliases(&readings, &homes, dir))
}

impl Offering {
    pub fn of(node: &Node, home: Option<&Path>) -> Result<Self, Failure> {
        Self::session(node, home, None)
    }

    pub fn session(node: &Node, home: Option<&Path>, observed: Option<&[String]>) -> Result<Self, Failure> {
        let context = super::Context::of(node)?;
        let kept = kept::read(node).map_err(|error| Failure::new(format!("reading the agents' logins: {error}")))?;
        let dir = home.unwrap_or(&context.claude_default);
        let fallback = match observed {
            None => latest(node, &context, &kept, dir)?,
            Some(_) => None,
        };
        let catalog = super::claude_catalog::current(node, dir);
        Ok(Self { rows: table::offers(observed.or(fallback.as_deref()), &edits(&kept, dir), catalog.as_deref()) })
    }

    pub fn efforts(&self, id: &str) -> &[String] {
        self.rows.iter().find(|m| m.id == id).map_or(&[], |m| &m.efforts)
    }

    pub fn effort_for(&self, model: &str, effort: Option<String>) -> Option<String> {
        effort.filter(|e| self.efforts(model).contains(e))
    }

    pub fn offers(&self, model: &str) -> bool {
        self.rows.iter().any(|row| row.id == model)
    }

    /// Refuses a model the login does not offer, naming those it does.
    pub fn require(&self, model: &str) -> Result<(), Failure> {
        if self.offers(model) {
            return Ok(());
        }
        let ids: Vec<_> = self.rows.iter().map(|m| m.id.as_str()).collect();
        if ids.is_empty() {
            return Err(none_offered());
        }
        Err(Failure::not_run(format!("this Claude Code login does not offer {model}; it offers {}", ids.join(", "))))
    }

    /// The model a conversation starts on when none was named: `preferred`
    /// (the account's own choice) when the login offers it, else the explicit login default.
    pub fn starting(&self, preferred: Option<&str>) -> Result<String, Failure> {
        preferred
            .filter(|preferred| self.offers(preferred))
            .map(str::to_owned)
            .or_else(|| {
                self.rows.iter().find(|row| row.default).or_else(|| self.rows.first()).map(|row| row.id.clone())
            })
            .ok_or_else(none_offered)
    }

    /// The model and effort a conversation goes on with: `model` while the
    /// login offers it, else the one it starts on, with no effort named.
    pub fn kept_or_starting(
        &self,
        model: Option<String>,
        effort: Option<String>,
        preferred: Option<&str>,
    ) -> Result<(String, Option<String>), Failure> {
        match model {
            Some(model) if self.offers(&model) => {
                let effort = self.effort_for(&model, effort);
                Ok((model, effort))
            }
            _ => Ok((self.starting(preferred)?, None)),
        }
    }
}

fn none_offered() -> Failure {
    Failure::not_run(
        "this Claude Code login offers no model now; whoever holds its machine adds one under the login's 「⋯」 on the agents page",
    )
}

/// Changes the models the Claude Code login `dir` here offers. A change
/// that would leave it none is refused. Its conversations on a model it no
/// longer offers move to the one it starts on.
pub(crate) async fn change(
    node: &Arc<Node>,
    agent: &AgentName,
    dir: &Path,
    change: &ModelChange,
) -> Result<(), Failure> {
    if agent.as_str() != "claude" {
        return Err(Failure::not_run("only Claude Code's models are the World's to list; Codex lists its own"));
    }
    let known = super::known_dir(node, agent, dir)?;
    if matches!(change, ModelChange::Refresh) {
        return super::claude_catalog::redetect(node, known).await;
    }
    let ctx = super::Context::of(node)?;
    let record = kept::read(node).map_err(|e| Failure::new(e.to_string()))?;
    let aliases = latest(node, &ctx, &record, dir)?;
    let catalog = super::claude_catalog::current(node, dir);
    let automatic = table::offers(aliases.as_deref(), &ModelEdits::default(), catalog.as_deref());
    let listed = |id: &str| automatic.iter().any(|row| row.id == id);
    let kept_dir = dir.to_path_buf();
    let removed = kept::change(node, move |kept| {
        let mut changed = edits(kept, &kept_dir);
        let before = table::offers(aliases.as_deref(), &changed, catalog.as_deref());
        let custom = changed.added.clone();
        changed
            .apply(
                change,
                |id| {
                    table::find(id).is_some()
                        || listed(id)
                        || (id.starts_with("claude-") && custom.iter().any(|added| added == id))
                        || catalog.as_ref().is_some_and(|c| c.models.iter().any(|row| row.id == id))
                },
                listed,
            )
            .map_err(Failure::not_run)?;
        let after = table::offers(aliases.as_deref(), &changed, catalog.as_deref());
        if after.is_empty() {
            return Err(Failure::not_run("a login offers at least one model; add another before taking this one out"));
        }
        kept.claude.models.retain(|kept| !crate::homes::same_dir(&kept.dir, &kept_dir));
        if !changed.is_empty() {
            kept.claude.models.push(KeptModels { dir: kept_dir, edits: changed });
        }
        // A cold or failed discovery is not a request to move other
        // conversations off their current model.
        Ok(before.into_iter().map(|m| m.id).filter(|id| !after.iter().any(|m| m.id == *id)).collect::<Vec<_>>())
    })
    .map_err(|error| Failure::new(format!("keeping the login's models: {error}")))??;
    if !removed.is_empty() {
        crate::claude::model_list::follow(node, dir.to_path_buf(), removed);
    }
    Ok(())
}
