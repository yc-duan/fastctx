//! Resolve a text save against the latest goal. Keep delayed controls tied to their original goal.

use fastctx_client::World;
use fastctx_types::ResidentId;
use fastctx_types::access::{HubAccount, Written};
use fastctx_types::goals::{self, Request, Status, Updated, UserChange};

#[derive(Clone)]
pub(super) enum Change {
    Write { objective: String, standing: bool },
    Pause,
    Resume,
    Clear,
}

pub(super) enum Failed {
    Elsewhere(Box<goals::View>),
    Why(String),
}

impl Change {
    fn apply(&self, view: &goals::View) -> UserChange {
        match self {
            Change::Write { objective, standing }
                if view.goal.as_ref().is_none_or(|g| g.status == Status::Complete) =>
            {
                UserChange::Open { objective: objective.clone(), standing: *standing }
            }
            Change::Write { objective, .. } => UserChange::Edit { objective: objective.clone() },
            Change::Pause => UserChange::Pause,
            Change::Resume => UserChange::Resume,
            Change::Clear => UserChange::Clear,
        }
    }
}

pub(super) async fn changed(
    world: World,
    resident: ResidentId,
    machine: Written,
    account: Option<HubAccount>,
    mut view: Box<goals::View>,
    action: Change,
) -> Result<Box<goals::View>, Failed> {
    let why = |error: fastctx_client::Error| Failed::Why(error.to_string());
    let original = view.goal.as_ref().map(|goal| goal.id.clone());
    for _ in 0..3 {
        let operation = fastctx_client::composer::watch_id().map_err(|error| Failed::Why(error.to_string()))?;
        let request = Request::Change { operation, expected: view.version, change: action.apply(&view) };
        let make = |request| world.goal(resident.clone(), Some(machine.clone()), account.clone(), request);
        if let Updated::Goal { view } = make(request).await.map_err(why)? {
            return Ok(view);
        }
        let Updated::Goal { view: latest } = make(Request::Read).await.map_err(why)? else {
            break;
        };
        view = latest;
        if !matches!(action, Change::Write { .. }) && view.goal.as_ref().map(|g| &g.id) != original.as_ref() {
            break;
        }
    }
    Err(Failed::Elsewhere(view))
}
