//! Preserve one login identity across default and explicit directory spellings.

use std::path::{Path, PathBuf};

use fastctx_types::access::Purpose;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::{AccountName, AgentName, MachineName};

use super::Link;

fn spelling(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.as_bytes().get(1) == Some(&b':') || text.starts_with('\\') {
        text.replace('\\', "/").to_lowercase().trim_end_matches('/').to_string()
    } else {
        text.trim_end_matches('/').to_string()
    }
}

/// When an older grant might be a second spelling of the same login,
/// ask the machine before combining or changing those grants.
pub(super) fn may_alias(a: &Option<PathBuf>, b: &Option<PathBuf>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => spelling(a) == spelling(b),
        _ => true,
    }
}

pub(super) fn canonical(home: Option<&Path>, homes: &[(PathBuf, bool)]) -> Option<PathBuf> {
    let home = home?;
    match homes.iter().find(|(dir, _)| spelling(dir) == spelling(home)) {
        Some((_, true)) => None,
        Some((dir, false)) => Some(dir.clone()),
        None => Some(home.to_path_buf()),
    }
}

/// Reading a migrated room, watching it and editing a draft are not
/// permission to act for the opener. Only sending words is a use.
fn using_resident(call: &RemoteCall) -> Option<&fastctx_types::ResidentId> {
    use fastctx_types::composer::{Change, Request};
    match call {
        RemoteCall::Talk { to, .. } => Some(to),
        RemoteCall::Composer { resident, request: Request::Mutate { mutation } }
            if matches!(
                mutation.change,
                Change::Send { .. } | Change::SendDocument { .. } | Change::SendQueued { .. }
            ) =>
        {
            Some(resident)
        }
        _ => None,
    }
}

impl Link {
    pub(super) async fn has_codex_budget(
        &self,
        machine: &MachineName,
        account: &AccountName,
        home: Option<&Path>,
    ) -> Result<bool, String> {
        if self.view().is_me(machine) {
            return self.inner.node.codex_budget(home.map(Path::to_owned)).await;
        }
        let reply = Box::pin(self.inner.call(machine, account, Purpose::Look, RemoteCall::AgentLogins, None))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.message)?;
        let RemoteReply::AgentLogins(logins) = reply else { return Ok(false) };
        Ok(logins.codex.listed.iter().any(|login| {
            login.codex_budget() && home.map_or(login.default, |dir| spelling(&login.dir) == spelling(dir))
        }))
    }

    pub(super) async fn login_homes(
        &self,
        machine: &MachineName,
        account: &AccountName,
        agent: &AgentName,
    ) -> Result<Vec<(PathBuf, bool)>, String> {
        if self.view().is_me(machine) {
            return self.inner.node.login_homes(agent);
        }
        let reply = Box::pin(self.inner.call(machine, account, Purpose::Look, RemoteCall::AgentLogins, None))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.message)?;
        let RemoteReply::AgentLogins(logins) = reply else {
            return Err(format!("upgrade {machine} to identify its agent logins"));
        };
        let logins = logins.of(agent.as_str()).ok_or_else(|| format!("unknown agent {agent}"))?;
        Ok(logins.listed.iter().chain(&logins.candidates).map(|login| (login.dir.clone(), login.default)).collect())
    }

    pub(super) async fn login_call(
        &self,
        to: &MachineName,
        account: &AccountName,
        mut call: RemoteCall,
    ) -> Result<RemoteCall, String> {
        if let Some(resident) = using_resident(&call) {
            let view = self.view();
            if view.login_transfer
                && view.logged_in(&view.me, account)
                && !view.may_act_for(account, to)
                && view.assisting(account, to).any(|a| a.agent == resident.agent())
            {
                let request = crate::wire::Question::ResumeResident {
                    account: account.clone(),
                    address: fastctx_types::Address { machine: to.clone(), resident: resident.clone() },
                };
                if !matches!(self.inner.ask(request).await?, crate::wire::Told::Done) {
                    return Err("the requested login was not confirmed".into());
                }
                self.inner.refresh().await?;
            }
        }
        let (agent, home) = match &mut call {
            RemoteCall::Open { agent, home, .. } => (agent, home),
            RemoteCall::Ask { started, .. } => (&mut started.callee.login.agent, &mut started.callee.login.home),
            _ => return Ok(call),
        };
        let view = self.view();
        // With machine access the destination resolves the chosen directory
        // against its current settings. A newly connected login may not yet
        // appear in its last published inventory.
        if view.rights(account, to).hands
            || (home.is_none() && view.assisting(account, to).any(|entry| entry.is(agent, None)))
        {
            return Ok(call);
        }
        let homes = self.login_homes(to, account, agent).await?;
        let identity = canonical(home.as_deref(), &homes);
        // Older hubs compare the original spelling. Use the matching grant's
        // spelling on the wire; the execution node records the canonical one.
        *home = view
            .assisting(account, to)
            .find(|entry| entry.agent == *agent && canonical(entry.home.as_deref(), &homes) == identity)
            .map(|entry| entry.home.clone())
            .unwrap_or(identity);
        Ok(call)
    }
}
