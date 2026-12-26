//! A private Codex workbench reviews a goal on an assisting host.
use super::*;
use fastctx_types::{
    ResidentId,
    background::{Action, Role},
    goals::{Request, Updated, UserChange},
    memories::Runner,
};

pub(super) async fn exercise(
    world: &World,
    host: &Path,
    working_plan: &Path,
    id: &ResidentId,
    login: &Path,
) -> Result<()> {
    let account = name("alice");
    let storage = fastctx_client::storage::settings(world, None, Some(account.clone())).await?;
    let computer = storage.devices.iter().find(|d| d.name == machine("alice-pc")).context("review computer")?;
    let runner = Runner {
        via: None,
        host: fastctx_types::memories::Host::Codex,
        device: computer.id.clone(),
        machine: computer.name.clone(),
        dir: login.into(),
        model: None,
        effort: None,
    };
    fastctx_client::background::request(
        world,
        &storage.hub,
        &account,
        Action::Configure { role: Role::Goal, expected: None, runner, illustrate: None },
    )
    .await?;
    let Updated::Goal { view } = world.goal(id.clone(), Some("host".parse()?), None, Request::Read).await? else {
        anyhow::bail!("goal read conflicted")
    };
    world
        .goal(
            id.clone(),
            Some("host".parse()?),
            None,
            Request::Change {
                operation: "placement-open-goal".into(),
                expected: view.version,
                change: UserChange::Open { objective: "PLACEMENT_GOAL_CANARY".into(), standing: false },
            },
        )
        .await?;
    world.talk(id.clone(),Some("host".parse()?),"ALICE_GOAL_REVIEW [[run: on alice-two <<'GOAL'\nset -e\nprintf 'PLACEMENT_BLOCKED_CANARY' > \"$FASTCTX_SCRATCH/blocked.md\"\nfastctx goal blocked --file \"$FASTCTX_SCRATCH/blocked.md\"\nGOAL]]".into()).await?;
    let mut reviewed = false;
    for _ in 0..480 {
        let updated = world.goal(id.clone(), Some("host".parse()?), None, Request::Read).await?;
        if serde_json::to_string(&updated)?.contains("PLACEMENT_REVIEW_CANARY") {
            reviewed = true;
            break;
        }
        pause().await;
    }
    record("the assigned Codex reviewer read the goal evidence and returned its verdict", reviewed, json!(null));
    let artifacts = working_plan.parent().unwrap().join("artifacts");
    let material = std::fs::read_dir(artifacts)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.join("full-materials.json").is_file())
        .context("working review artifacts")?;
    record(
        "complete review materials and evidence share the working computer",
        material.join("world-facts.json").is_file(),
        json!(material),
    );
    // A host that keeps its review records in its database has no folder of
    // them at all.
    let original = host.join("world/conversations").join(id.as_str()).join("books/goal-reviews");
    let leaked = match std::fs::read_dir(original) {
        Ok(entries) => entries.filter_map(Result::ok).any(|entry| {
            entry.path().join("full-materials.json").exists()
                || entry.path().join("world-facts.json").exists()
                || entry.path().join("previous-judgments.json").exists()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    record("the assisting host keeps no extra complete goal-material files", !leaked, json!(null));
    Ok(())
}
