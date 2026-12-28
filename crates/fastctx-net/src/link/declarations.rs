//! Capabilities learned on this connection, shared by the desktop and
//! phone clients. A display cache cannot establish wire compatibility.
//! A declaration never grants access: calls still go through admission.

use super::{CallFailure, Link, Way};
use crate::sign::PublicKey;
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    AccountName, MachineName,
    access::Purpose,
    remote::{RemoteCall, RemoteReply, RemoteResult},
    world::MachineFacts,
};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Declarations(Mutex<HashMap<(MachineName, AccountName), Declaration>>);

struct Declaration {
    route: (PublicKey, Way),
    facts: MachineFacts,
}

impl Link {
    fn route_to(&self, machine: &MachineName) -> Option<(PublicKey, Way)> {
        if !self.view_current() {
            return None;
        }
        let key = self.view().member(machine)?.key;
        let way = self.way_to(machine)?;
        if matches!(way, Way::Hub { since: None, .. }) {
            return None;
        }
        Some((key, way))
    }

    /// Reuse a peer's declaration on the same authenticated route only.
    pub async fn declared(&self, machine: &MachineName, account: &AccountName) -> Result<RemoteResult, CallFailure> {
        let before = self.route_to(machine);
        let index = (machine.clone(), account.clone());
        if let Some(route) = &before
            && let Some(declared) = self.inner.declarations.0.lock().get(&index)
            && &declared.route == route
        {
            return Ok(Ok(RemoteReply::Facts(declared.facts.clone())));
        }
        let answer = self.call(machine, account, Purpose::Look, RemoteCall::Facts).await?;
        if let Ok(RemoteReply::Facts(facts)) = &answer
            && let Some(route) = before
            && self.route_to(machine).as_ref() == Some(&route)
        {
            let mut current = self.inner.declarations.0.lock();
            if current.len() >= 1024
                && !current.contains_key(&index)
                && let Some(old) = current.keys().next().cloned()
            {
                current.remove(&old);
            }
            current.insert(index, Declaration { route, facts: facts.clone() });
        }
        Ok(answer)
    }

    /// An online delivery is safe only with an explicit declaration on
    /// this account and route. An on-disk version hint cannot enable it.
    pub fn compact_jobs(&self, machine: &MachineName, account: &AccountName) -> bool {
        let Some(route) = self.route_to(machine) else { return false };
        let index = (machine.clone(), account.clone());
        self.inner
            .declarations
            .0
            .lock()
            .get(&index)
            .is_some_and(|entry| entry.route == route && entry.facts.compact_jobs && entry.facts.completion_receipts)
    }

    pub(crate) fn control_read(&self, machine: &MachineName, account: &AccountName, call: &RemoteCall) -> bool {
        if !matches!(
            call,
            RemoteCall::Thumbnail { .. } | RemoteCall::AttachmentThumbnail { .. } | RemoteCall::Timeline { .. }
        ) || !call.contract().cancellable
            || self.inner.direct_link_for(machine, account, call).is_some_and(|conn| !conn.cancels)
        {
            return false;
        }
        let Some(route) = self.route_to(machine) else { return false };
        let index = (machine.clone(), account.clone());
        self.inner
            .declarations
            .0
            .lock()
            .get(&index)
            .is_some_and(|entry| entry.route == route && entry.facts.control_reads)
    }
}
