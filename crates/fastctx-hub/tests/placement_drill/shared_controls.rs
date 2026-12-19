//! Co-owners manage a conversation's goals without taking over the opener’s account.
use super::*;
use fastctx_types::{
    Address,
    goals::{Request as GoalRequest, Updated, UserChange},
};

async fn change(world: &World, address: &Address, change: UserChange, prefix: &str) -> Result<()> {
    for attempt in 0..60 {
        let Updated::Goal { view } =
            world.goal(address.resident.clone(), Some(address.machine.clone().into()), None, GoalRequest::Read).await?
        else {
            anyhow::bail!("goal read did not return its view")
        };
        let reply = world
            .goal(
                address.resident.clone(),
                Some(address.machine.clone().into()),
                None,
                GoalRequest::Change {
                    operation: format!("{prefix}-{attempt}"),
                    expected: view.version,
                    change: change.clone(),
                },
            )
            .await?;
        match reply {
            Updated::Goal { .. } => return Ok(()),
            Updated::Conflict { .. } => pause().await,
            other => anyhow::bail!("unexpected goal change: {other:?}"),
        }
    }
    anyhow::bail!("the shared goal kept changing")
}

pub(super) async fn exercise(owner: &World, bob: &World, address: &Address) -> Result<()> {
    change(bob, address, UserChange::Open { objective: "SHARED_GOAL_BOB".into(), standing: false }, "shared-goal-open")
        .await?;
    let shared =
        owner.goal(address.resident.clone(), Some(address.machine.clone().into()), None, GoalRequest::Read).await?;
    record(
        "a co-owner reads the goal from its actual account",
        matches!(shared,Updated::Goal { view } if view.account.account == name("bob") && view.goal.as_ref().is_some_and(|goal| goal.objective=="SHARED_GOAL_BOB")),
        json!(null),
    );
    change(owner, address, UserChange::Edit { objective: "SHARED_GOAL_OWNER_EDIT".into() }, "shared-goal-edit").await?;
    let read =
        bob.goal(address.resident.clone(), Some(address.machine.clone().into()), None, GoalRequest::Read).await?;
    record(
        "a co-owner changes the same goal without impersonating its opener",
        matches!(read,Updated::Goal { view } if view.account.account == name("bob") && view.goal.as_ref().is_some_and(|goal| goal.objective=="SHARED_GOAL_OWNER_EDIT")),
        json!(null),
    );
    change(owner, address, UserChange::Pause, "shared-goal-pause").await?;
    let network = bob.accounts().await?.hubs.first().context("the test network")?.name.clone();
    let reading = fastctx_types::background::Action::View { role: fastctx_types::background::Role::Goal };
    record(
        "a co-owner cannot read the opener's private review assignment",
        fastctx_client::background::request(owner, &network, &name("bob"), reading).await.is_err(),
        json!(null),
    );
    Ok(())
}
