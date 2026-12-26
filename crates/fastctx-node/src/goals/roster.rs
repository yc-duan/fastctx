//! Turn-level presence already carries the authorized list of conversations.
//! A list needs no per-colleague watch, host history or full goal record.

use crate::Node;
use fastctx_types::{
    access::Acting,
    goals::View,
    residents::Origin,
    town::{ResidentNow, TeamGoal},
};

pub(super) fn state(view: &View) -> Option<TeamGoal> {
    let goal = view.goal.as_ref()?;
    if view.pending.is_some() || goal.retired.is_some() || goal.account != view.account {
        return None;
    }
    Some(TeamGoal { status: goal.status, parent: goal.parent.clone() })
}

/// The role and account must come from the same conversation. In particular
/// an old local session must not publish an account choice on a second hub.
pub(crate) fn attach(node: &Node, residents: &mut [ResidentNow]) {
    for batch in residents.chunks_mut(64) {
        let views = node.goals.views.lock();
        if views.is_empty() {
            return;
        }
        for row in batch {
            if row.moved.is_some() || row.removed.is_some() || !matches!(row.about.origin, Origin::Colleague { .. }) {
                continue;
            }
            let Acting::Accounts { accounts } = &row.about.acting else { continue };
            let Some(view) = views.get(&row.about.id) else { continue };
            if accounts.as_slice() == std::slice::from_ref(&view.account) {
                row.team_goal = state(view);
            }
        }
    }
}
