//! Terminal goal changes use the same version check as the desktop client.
use super::{GoalArgs, GoalCommand};
use fastctx_types::{
    Call, Reply,
    goals::{HistoryPage, Request, Updated, UserChange, View, words},
};

pub(super) fn run(args: GoalArgs) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(args.of.as_deref().expect("addressed goal"))?;
    let account = match (args.account, args.hub) {
        (None, None) => None,
        (account, hub) => Some(crate::targets::account(hub.as_ref(), account, None)?),
    };
    let call = |request| Call::Goal {
        resident: resident.clone(),
        machine: machine.clone(),
        account: account.clone(),
        request,
    };
    let read = || -> anyhow::Result<Box<View>> {
        if let Reply::Goal { updated } = crate::ask::call(call(Request::Read))?.0
            && let Updated::Goal { view } = *updated
        {
            return Ok(view);
        }
        anyhow::bail!(words::EXPECTED_GOAL)
    };
    if args.past {
        if args.command.is_some() || args.expected.is_some() {
            anyhow::bail!("--past only reads prior goals");
        }
        return crate::targets::ask_and_print(call(Request::Past));
    }
    let change = match args.command {
        None if args.expected.is_none() => return crate::targets::ask_and_print(call(Request::Read)),
        Some(GoalCommand::History { page }) if args.expected.is_none() => {
            if page.is_some() {
                return crate::targets::ask_and_print(call(Request::History { page }));
            }
            let page = read()?.goal.map(|goal| {
                Box::new(HistoryPage { goal: goal.id, resident, previous: goal.history, decisions: goal.decisions })
            });
            return crate::targets::print(&Reply::Goal { updated: Box::new(Updated::History { page }) });
        }
        Some(GoalCommand::Set { objective, standing }) => UserChange::Open { objective: objective.read()?, standing },
        Some(GoalCommand::Edit(objective)) => UserChange::Edit { objective: objective.read()? },
        Some(GoalCommand::Pause { colleague: None }) => UserChange::Pause,
        Some(GoalCommand::Resume { colleague: None }) => UserChange::Resume,
        Some(GoalCommand::Clear) => UserChange::Clear,
        _ => anyhow::bail!("with --of, use set, edit, pause, resume, clear or history"),
    };
    let initial = if args.expected.is_none() { Some(read()?) } else { None };
    let mut expected = match args.expected {
        Some(value) => (value != 0).then_some(value),
        None => initial.as_ref().and_then(|view| view.version),
    };
    // Autonomous bookkeeping may change a version between the terminal's
    // own read and change. Retry only a definite conflict, only while the
    // user's target, state and activation are the same. Explicit versions
    // and uncertain deliveries are never retried.
    for attempt in 0.. {
        let request =
            Request::Change { operation: fastctx_client::composer::watch_id()?, expected, change: change.clone() };
        let reply = crate::ask::call(call(request))?.0;
        if let Reply::Goal { updated } = &reply
            && matches!(**updated, Updated::Conflict { .. })
        {
            if let Some(before) = &initial {
                let now = read()?;
                if same_goal(before, &now) {
                    // A standing goal can pause itself before the keypress
                    // lands. Preserve its reason and return the actual state.
                    if matches!(change, UserChange::Pause)
                        && now.goal.as_ref().is_some_and(|goal| {
                            goal.status == fastctx_types::goals::Status::Paused
                                && goal.claim.is_none()
                                && goal.stop.as_ref().is_some_and(|stop| stop.resume_at.is_none())
                        })
                    {
                        return crate::targets::print(&Reply::Goal { updated: Box::new(Updated::Goal { view: now }) });
                    }
                    if attempt < 5
                        && before
                            .goal
                            .as_ref()
                            .zip(now.goal.as_ref())
                            .is_some_and(|(a, b)| a.status == b.status && a.stop == b.stop && a.claim == b.claim)
                    {
                        expected = now.version;
                        continue;
                    }
                }
            }
            crate::targets::print(&reply)?;
            anyhow::bail!(words::CLI_CONFLICT)
        }
        if !matches!(reply, Reply::Goal { .. }) {
            anyhow::bail!(words::EXPECTED_GOAL);
        }
        return crate::targets::print(&reply);
    }
    unreachable!()
}

fn same_goal(before: &View, after: &View) -> bool {
    if before.account != after.account || before.pending.is_some() || after.pending.is_some() {
        return false;
    }
    let (Some(a), Some(b)) = (&before.goal, &after.goal) else { return false };
    a.id == b.id
        && a.objective == b.objective
        && a.owner == b.owner
        && a.standing == b.standing
        && a.runtime.activation == b.runtime.activation
        && a.retired == b.retired
}
