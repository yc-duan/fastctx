//! Match a committed allowance against this member's own copy of the
//! directory. Other directory changes cannot acknowledge the edit.

use super::{AccountName, Assist, Change, Link};
use crate::directory::View;
use std::time::Duration;

pub(in crate::link) struct Expected {
    row: Assist,
    manager: bool,
    common: bool,
}

impl Link {
    pub(super) async fn common_limits(
        &self,
        actor: &AccountName,
        requested: &Assist,
        assisting: bool,
        purge: bool,
        shown: Vec<fastctx_types::access::GrantId>,
    ) -> Result<(), String> {
        let view = self.view();
        if !view.assist_edits || !assisting || purge || shown.is_empty() || !view.holds(actor, &requested.machine) {
            return Err("this login's common limits cannot be changed as shown".into());
        }
        let first = view
            .assists
            .iter()
            .find(|entry| entry.same(requested))
            .ok_or("the selected assistance changed; read the login again")?;
        let change = Change::Assist {
            machine: first.machine.clone(),
            to: first.account.clone(),
            agent: first.agent.clone(),
            home: first.home.clone(),
            assisting: true,
            until: first.until,
            weekly: first.weekly,
            daily: first.daily,
            five_hour: requested.five_hour,
            turns: requested.turns,
            share: first.share,
            manages: first.manages,
            direct: None,
            purge: Vec::new(),
            replaces: Vec::new(),
            edit: Some(crate::wire::AssistEdit::Limits(shown)),
        };
        self.manage(actor, change).await.map(|_| ())
    }
}

impl Expected {
    pub(in crate::link) fn for_edit(view: &View, actor: &AccountName, change: &Change) -> Option<Self> {
        let Change::Assist {
            machine,
            to,
            agent,
            home,
            assisting: true,
            until,
            weekly,
            daily,
            five_hour,
            turns,
            share,
            manages,
            direct: None,
            purge,
            replaces,
            edit,
        } = change
        else {
            return None;
        };
        if !view.purges || view.revision == 0 || !purge.is_empty() || !replaces.is_empty() {
            return None;
        }
        let old = view.assists.iter().find(|old| {
            old.machine == *machine && old.account == *to && old.is(agent, home.as_deref()) && old.grant.is_some()
        })?;
        let manager = !view.holds(actor, machine);
        let mut row = Assist::clone(old);
        row.share = if agent.as_str() == "codex" { share.or(row.share).filter(|s| *s != 0) } else { *share };
        if !manager {
            if row.until != *until || manages.is_some_and(|value| value != row.manages()) {
                return None;
            }
            row.weekly = *weekly;
            row.daily = *daily;
            row.five_hour = *five_hour;
            row.turns = *turns;
            row.manages = manages.or(row.manages);
        }
        Some(Self { row, manager, common: matches!(edit, Some(crate::wire::AssistEdit::Limits(_))) })
    }

    fn observed(&self, view: &View) -> bool {
        if self.common {
            let mut matched = false;
            for entry in view.assists.iter().filter(|entry| {
                entry.machine == self.row.machine && entry.is(&self.row.agent, self.row.home.as_deref())
            }) {
                if entry.five_hour != self.row.five_hour || entry.turns != self.row.turns {
                    return false;
                }
                matched |= entry.grant == self.row.grant;
            }
            return matched;
        }
        view.assists.iter().any(|row| {
            if self.manager {
                // The hub computes the legacy dollar quota for co-managers.
                row.same(&self.row) && row.grant == self.row.grant && row.share == self.row.share
            } else {
                row.as_ref() == &self.row
            }
        })
    }

    pub(in crate::link) async fn arrived(&self, link: &Link) -> bool {
        // A reply and the view delta run on separate queues. A missed
        // delta, a competing edit or an earlier hub takes a full reading.
        tokio::time::timeout(Duration::from_millis(160), async {
            loop {
                let updated = link.inner.view_updates.notified();
                if self.observed(&link.view()) && link.view_current() {
                    return;
                }
                updated.await;
            }
        })
        .await
        .is_ok()
    }
}
