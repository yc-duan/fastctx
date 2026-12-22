//! Refresh only the login whose usage moved. A report holding its ledger
//! cannot erase the last published windows, or delay other logins.

use super::build::read;
use crate::{
    Node,
    logins::{kept, limits},
    usage,
};
use fastctx_types::{
    agents::{AgentLimits, Fact},
    ipc::Failure,
    logins::{LedgerWeek, Login, RefreshPending},
};
use std::{sync::Arc, time::Instant};

struct Reading {
    limits: Fact<AgentLimits>,
    week: Option<LedgerWeek>,
    waiting: bool,
}

pub(super) async fn refresh(
    node: &Arc<Node>,
    record: &Arc<kept::Kept>,
    agent: &str,
    login: &mut Login,
    deadline: Instant,
) {
    if login.refresh_pending == Some(RefreshPending::Usage) {
        login.refresh_pending = None;
    }
    if !login.workbench {
        login.limits = Fact::unavailable("only the workbench reads limits");
        login.ledger = None;
        return;
    }
    let identity = record.of(agent).logins.iter().find(|one| crate::homes::same_dir(&one.dir, &login.dir));
    if login.identity.as_ref() != identity.map(|one| &one.identified) {
        login.limits = Fact::unavailable("the login changed while reading its usage");
        login.ledger = None;
        login.refresh_pending = Some(RefreshPending::Inventory);
        return;
    }
    let account = identity.and_then(|one| match &one.identified.who {
        Fact::Known { value } => Some(usage::accounts::key(value, one.account_generation())),
        _ => None,
    });
    let (reading, kept, dir, name) = (node.clone(), record.clone(), login.dir.clone(), agent.to_owned());
    let next = read(node, deadline, "reading the login's usage", move || {
        fastctx_platform::readings::counter("logins.usage.read").add(1);
        let subscription = if name == "codex"
            && let Some(account) = account.as_deref()
        {
            let current = kept.codex.logins.iter().find(|one| crate::homes::same_dir(&one.dir, &dir));
            let base = current.and_then(|one| one.subscription());
            usage::accounts::subscription(&reading, &dir, account, base).map_err(|e| Failure::new(e.to_string()))?
        } else {
            false
        };
        let windows = usage::display_limits(&reading, &name, &dir, account.as_deref())
            .map_err(|error| Failure::new(error.to_string()))?;
        let limits = if name == "codex" {
            let raw = limits::raw_of(&kept, &dir);
            if let Some(mut windows) = windows {
                if let Fact::Known { value } = raw {
                    windows.credits = value.credits;
                }
                Fact::known(windows)
            } else {
                raw
            }
        } else {
            windows.map_or_else(|| Fact::unavailable("no session in this login has read its limits yet"), Fact::known)
        };
        let tell = subscription || (name == "claude" && reading.earlier.ledger_in_logins());
        let week = if tell { usage::ledger_week(&reading, &name, &dir, account.as_deref()) } else { None };
        Ok(Reading { limits, waiting: tell && week.is_none(), week })
    })
    .await;

    let waiting = match next {
        Ok(Reading { limits, week, waiting }) => {
            login.limits = limits;
            if !waiting {
                login.ledger = week;
            }
            waiting
        }
        Err(error) => {
            if !matches!(login.limits, Fact::Known { .. }) {
                login.limits = Fact::failed(error.message);
            }
            true
        }
    };
    if waiting {
        fastctx_platform::readings::counter("logins.usage.deferred").add(1);
    }
    if login.refresh_pending != Some(RefreshPending::Inventory) {
        login.refresh_pending = waiting.then_some(RefreshPending::Usage);
    }
}
