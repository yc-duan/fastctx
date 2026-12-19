//! Codex's limits as its app-servers read them or push them while a login's
//! sessions run, kept with when they came (`world-agent-logins.md`, 额度):
//! a push is merged into what was last read, as Codex asks. A fresh read is
//! made only when the user asks for one.

use std::path::Path;
use std::sync::Arc;

use fastctx_hosts::codex::{LimitsHow, LimitsReport};
use fastctx_types::AgentName;
use fastctx_types::agents::{AgentLimits, Fact};
use fastctx_types::ipc::Failure;
use tokio::sync::mpsc;

use super::kept::{self, KeptLimits};
use crate::Node;

/// Keeps every report as it comes; one that changed the login's windows
/// can stop a turn on it at an assistance's allowance.
pub(crate) fn listen(node: Arc<Node>, mut reports: mpsc::UnboundedReceiver<LimitsReport>) {
    fastctx_platform::task::spawn(async move {
        while let Some(report) = reports.recv().await {
            let (keeping, home) = (node.clone(), report.home.clone());
            let kept = fastctx_platform::task::spawn_blocking(move || keep(&keeping, report)).await;
            match kept {
                Ok(Ok(true)) => {
                    // A fault here is this report's: the next is still kept.
                    let read = crate::usage::after_reading(&node, "codex", &home);
                    if let Err(fault) = fastctx_platform::task::guarded(read).await {
                        node.log.line(format_args!("after reading Codex's limits: {fault}"));
                    }
                }
                Ok(Ok(false)) => {}
                Ok(Err(error)) => node.log.line(format_args!("keeping Codex's limits: {error}")),
                Err(error) => node.log.line(format_args!("keeping Codex's limits: {error}")),
            }
        }
    });
}

/// Records one report of a Codex login's limits, and keeps it as a reading
/// of the login's windows in its usage ledger. Whether that reading changed
/// them.
pub(super) fn keep(node: &Node, report: LimitsReport) -> std::io::Result<bool> {
    let (home, at) = (report.home.clone(), report.at);
    let _keeping = node.logins.keeping.lock();
    let mut kept = kept::read(node)?;
    let Some((observed, identity)) = &report.owner else { return Ok(false) };
    let account = if identity.email.is_some() || identity.organization.is_some() {
        Some(crate::usage::accounts::key(identity, &()))
    } else {
        crate::usage::accounts::at(node, "codex", &home, *observed)?
    };
    let found = |limits: &[KeptLimits]| {
        limits.iter().position(|known| crate::homes::same_dir(&known.dir, &home) && known.account == account)
    };
    let prior = found(&kept.codex.limits).map(|index| {
        let known = &kept.codex.limits[index];
        (known.buckets.clone(), known.at)
    });
    {
        let limits = &mut kept.codex.limits;
        let index = found(limits);
        if index.is_some_and(|index| limits[index].at > at) {
            return Ok(false);
        }
        match report.how {
            LimitsHow::Read(answer) => {
                let buckets = fastctx_hosts::codex::buckets(&answer);
                let fresh = KeptLimits { dir: report.home.clone(), at: report.at, buckets, account: account.clone() };
                match index {
                    Some(index) => limits[index] = fresh,
                    None => limits.push(fresh),
                }
            }
            LimitsHow::Updated(update) => {
                let entry = match index {
                    Some(index) => &mut limits[index],
                    None => {
                        limits.push(KeptLimits {
                            dir: report.home.clone(),
                            at: report.at,
                            buckets: Default::default(),
                            account: account.clone(),
                        });
                        limits.last_mut().expect("just pushed")
                    }
                };
                fastctx_hosts::codex::merge(&mut entry.buckets, &update);
                entry.at = report.at;
            }
        }
    }
    // Codex pushes the windows with each turn, nearly always as they were:
    // a push that only says when they were seen is kept at most once a
    // minute.
    let seen_only = prior.is_some_and(|(buckets, then)| {
        found(&kept.codex.limits).is_some_and(|index| kept.codex.limits[index].buckets == buckets)
            && at.duration_since(then) < jiff::SignedDuration::from_secs(60)
    });
    // Publish credits only after the matching windows are committed,
    // so a reader of the new snapshot cannot see the previous quota period.
    let changed = match raw_for(&kept, &home, &account) {
        Fact::Known { value } => crate::usage::codex_reading(node, &home, value.windows, at, account)?,
        _ => false,
    };
    if !seen_only {
        kept::write(node, &kept)?;
        super::snapshot::quota(node, "codex", &home);
    }
    Ok(changed)
}

/// The limits of the Codex login in `dir` as they were last read or pushed.
pub(crate) fn kept_of(node: &Node, dir: &Path) -> std::io::Result<Fact<AgentLimits>> {
    Ok(of(node, &kept::read(node)?, dir))
}

/// The kept limits of the Codex login in `dir`.
pub(super) fn of(node: &Node, kept: &kept::Kept, dir: &Path) -> Fact<AgentLimits> {
    if kept.codex.logins.iter().any(|login| {
        crate::homes::same_dir(&login.dir, dir)
            && matches!(&login.identified.who, Fact::Known { value }
            if matches!(value.method.as_deref(), Some("apiProvider" | "apiKey")))
    }) {
        return Fact::unavailable("API logins do not use ChatGPT subscription limits");
    }
    let raw = raw_of(kept, dir);
    let Some(mut merged) = crate::usage::last_limits(node, "codex", dir) else { return raw };
    if let Fact::Known { value } = raw {
        merged.credits = value.credits;
    }
    Fact::known(merged)
}

pub(super) fn raw_of(kept: &kept::Kept, dir: &Path) -> Fact<AgentLimits> {
    let account = kept.codex.logins.iter().find(|login| crate::homes::same_dir(&login.dir, dir)).and_then(|login| {
        match &login.identified.who {
            Fact::Known { value } => Some(crate::usage::accounts::key(value, login.account_generation())),
            _ => None,
        }
    });
    let current = raw_for(kept, dir, &account);
    if matches!(current, Fact::Unavailable { .. })
        && !kept.codex.limits.iter().any(|known| crate::homes::same_dir(&known.dir, dir) && known.account.is_some())
    {
        return raw_for(kept, dir, &None);
    }
    current
}
fn raw_for(kept: &kept::Kept, dir: &Path, account: &Option<String>) -> Fact<AgentLimits> {
    match kept.codex.limits.iter().find(|known| crate::homes::same_dir(&known.dir, dir) && &known.account == account) {
        Some(known) => fastctx_hosts::codex::limits_of(&known.buckets, known.at),
        None => Fact::unavailable("not read yet"),
    }
}

/// Reads a login's limits afresh: Codex's through its app-server, the
/// running one or one started for the reading; Claude Code reads its own
/// only in a session at work, so nothing can be asked of it. Only with
/// the workbench open in the login: otherwise no agent is started and
/// nothing is asked of its maker (`world-layers.md`), whoever asks and from
/// wherever.
pub(crate) async fn read(node: &Arc<Node>, agent: &AgentName, dir: &Path) -> Result<(), Failure> {
    if !super::workbench::is_open(node, &fastctx_types::access::Acting::Here, agent.as_str(), Some(dir)) {
        return Err(Failure::refused(super::workbench::CLOSED));
    }
    {
        let (node, agent, dir) = (node.clone(), agent.clone(), dir.to_path_buf());
        fastctx_platform::task::spawn_blocking(move || super::known(&node, &agent, &dir))
            .await
            .map_err(|error| Failure::new(error.to_string()))??;
    }
    if agent.as_str() == crate::antigravity::HOST {
        return crate::antigravity::limits::read(node, dir).await.map(|_| ());
    }
    if agent.as_str() != "codex" {
        return Err(Failure::not_run(
            "Claude Code reads its limits only in a session at work; they are shown as its sessions last read them",
        ));
    }
    let asked = super::identify::codex(node, dir, true).await;
    let Some((at, answer)) = asked.limits else {
        return Err(Failure::new(match asked.identified.who {
            Fact::Known { value } if matches!(value.method.as_deref(), Some("apiProvider" | "apiKey")) => {
                "API logins do not use ChatGPT subscription limits".to_string()
            }
            Fact::Known { value } if !value.logged_in => format!("no one is logged in to {}", dir.display()),
            Fact::Known { .. } => format!("Codex read no limits for {}", dir.display()),
            Fact::Unavailable { reason } | Fact::Failed { reason } => reason,
        }));
    };
    let (keeping, home) = (node.clone(), dir.to_path_buf());
    let changed = fastctx_platform::task::spawn_blocking(move || {
        let context = super::Context::of(&keeping).map_err(|error| std::io::Error::other(error.message))?;
        kept::change(&keeping, |record| {
            if let Some(login) = record.codex.logins.iter_mut().find(|login| crate::homes::same_dir(&login.dir, &home))
            {
                login.identified = asked.identified.clone();
                login.sign(
                    super::sign_in::now(&context, "codex", &home),
                    super::sign_in::credential(&context, "codex", &home),
                );
            }
        })?;
        keep(&keeping, super::identify::limits_read(&home, at, answer, &asked.identified.who))
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?
    .map_err(|error| Failure::new(format!("keeping Codex's limits: {error}")))?;
    if changed {
        crate::usage::after_reading(node, "codex", dir).await;
    }
    Ok(())
}
