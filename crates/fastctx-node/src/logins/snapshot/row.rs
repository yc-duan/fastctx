//! One login's display, with no external read on the list's answering path.
use super::build::{Aliases, failure, read};
use crate::{
    Node,
    logins::{self, Context, kept},
};

use fastctx_types::{
    agents::{AgentHome, Fact, Integration},
    ipc::Failure,
    logins::{Found, Login, RefreshPending},
};
use std::{path::Path, sync::Arc, time::Instant};

#[allow(clippy::too_many_arguments)]
pub(super) async fn one(
    node: &Arc<Node>,
    context: &Arc<Context>,
    record: &Arc<kept::Kept>,
    homes: Arc<Vec<AgentHome>>,
    aliases: Option<Arc<Aliases>>,
    agent: &'static str,
    dir: &Path,
    found: Found,
    prior: Option<&Login>,
    deadline: Instant,
) -> Result<Login, Failure> {
    let dir_owned = dir.to_path_buf();
    let (ctx, location, kept, reading) = (context.clone(), dir_owned.clone(), record.clone(), node.clone());
    let (integration, known, workbench) = read(node, deadline, "reading the login's connection state", move || {
        let integration = logins::standing(&ctx, logins::host(agent)?, &location).map_err(Failure::new)?;
        let known = kept.of(agent).logins.iter().find(|login| crate::homes::same_dir(&login.dir, &location)).cloned();
        let workbench = integration == Integration::In
            && logins::workbench::is_open(&reading, &fastctx_types::access::Acting::Here, agent, Some(&location));
        Ok((integration, known, workbench))
    })
    .await?;
    let prior = prior.filter(|old| old.identity.as_ref() == known.as_ref().map(|one| &one.identified));
    let mut incomplete = false;
    let (reading, dir, saved) = (node.clone(), dir_owned.clone(), known.clone());
    let mut launcher = match read(node, deadline, "finding the login's program", move || {
        Ok(logins::program::now(&reading, agent, &dir, saved.as_ref()))
    })
    .await
    {
        Ok(launcher) => launcher,
        Err(error) => {
            failure(node, "program", &error);
            incomplete = true;
            prior.and_then(|login| login.launcher.clone())
        }
    };
    let (models, model_edits, model_discovery) = if agent == "codex" {
        (known.as_ref().map(|login| login.models.clone()).unwrap_or_default(), None, None)
    } else {
        incomplete |= aliases.is_none();
        let fallback = if aliases.is_none() { prior.map(|old| old.models.clone()) } else { None };
        let (dir, kept, reading) = (dir_owned.clone(), record.clone(), node.clone());
        match read(node, deadline, "assembling Claude models", move || {
            let edits = logins::models::edits(&kept, &dir);
            let (catalog, discovery) = if workbench {
                let (catalog, discovery) = logins::claude_catalog::snapshot(&reading, &dir);
                (catalog, Some(discovery))
            } else {
                (None, None)
            };
            let models = aliases
                .map(|aliases| {
                    fastctx_hosts::claude::models::agent_models(
                        logins::models::aliases(&aliases, &homes, &dir).as_deref(),
                        &edits,
                        catalog.as_deref(),
                    )
                })
                .or(fallback)
                .unwrap_or_default();
            Ok((models, Some(edits), catalog, discovery))
        })
        .await
        {
            Ok((models, edits, catalog, discovery)) => {
                if let (Some(host), Some(catalog)) = (&mut launcher, catalog) {
                    host.version = Some(catalog.version.clone());
                }
                (models, edits, discovery)
            }
            Err(error) => {
                failure(node, "Claude models", &error);
                incomplete = true;
                prior
                    .map(|old| {
                        (old.models.clone(), old.model_edits.clone(), old.model_discovery.clone().filter(|_| workbench))
                    })
                    .unwrap_or_default()
            }
        }
    };
    let unattended = if agent == "claude" && integration == Integration::In {
        let (ctx, dir) = (context.clone(), dir_owned.clone());
        match read(node, deadline, "reading Claude consent", move || {
            fastctx_install::apply::claude_consent_at(&ctx.places, &dir)
                .map_err(|error| Failure::new(error.to_string()))
        })
        .await
        {
            Ok(accepted) => Some(accepted),
            Err(error) => {
                failure(node, "Claude consent", &error);
                incomplete = true;
                prior.and_then(|old| old.unattended)
            }
        }
    } else {
        None
    };
    let (reading, dir, kept) = (node.clone(), dir_owned.clone(), record.clone());
    let (drift, auto_title, week, swing) = read(node, deadline, "reading login preferences", move || {
        Ok((
            logins::refresh::of(&reading, agent, &dir),
            agent == "codex" && !kept.codex.untitled.iter().any(|known| crate::homes::same_dir(known, &dir)),
            crate::usage::week(&reading, agent, &dir),
            crate::usage::swing(&reading, agent, &dir),
        ))
    })
    .await
    .unwrap_or_else(|error| {
        failure(node, "preferences", &error);
        incomplete = true;
        prior.map(|old| (old.drift.clone(), old.auto_title, old.week, old.swing)).unwrap_or_default()
    });
    let mut login = Login {
        dir: dir_owned.clone(),
        default: found == Found::Default,
        found,
        identity: known.map(|login| login.identified),
        limits: prior.map(|old| old.limits.clone()).unwrap_or_else(|| Fact::unavailable("not read yet")),
        programs: if found == Found::Default {
            (0..record.of(agent).programs.len() as u32).collect()
        } else {
            Vec::new()
        },
        integration,
        unattended,
        auto_title,
        // No reset is looked for in the readings any more.
        reset_in_place: false,
        week,
        swing,
        launcher,
        program_ready: None,
        models,
        model_edits,
        model_discovery,
        idle_compaction: None,
        change: None,
        // An earlier registration may also contain edits that need a
        // reviewed takeover before this login can be brought up to date.
        drift: if matches!(integration, Integration::In | Integration::Old) { drift } else { None },
        workbench,
        ledger: prior.and_then(|old| old.ledger.clone()),
        mine: None,
        pauses: Vec::new(),
        auto_off: false,
        refresh_pending: incomplete.then_some(RefreshPending::Inventory),
    };
    super::quota::refresh(node, record, agent, &mut login, deadline).await;
    Ok(login)
}
