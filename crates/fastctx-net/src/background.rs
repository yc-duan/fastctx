//! Bounded, single-record reads for background work. A worker subscribes
//! to its assignment and the plan listing, not to every document it reads.

use crate::{link::Link, memories};
use fastctx_types::{
    AccountName, MachineName,
    access::HubAccount,
    account_records::{Request, Response},
    background::{Role, SETTINGS, Settings},
};
use serde::{Serialize, de::DeserializeOwned};

pub async fn read<T: DeserializeOwned>(
    link: &Link,
    account: &AccountName,
    kind: &str,
    key: &str,
) -> Result<(Option<u64>, Option<T>), String> {
    let req = Request::ReadOnce { kind: kind.into(), key: key.into() };
    let Response::Read { record } = link.account_records(account, req).await? else {
        return Err("the hub did not return a background task record".into());
    };
    let Some(record) = record else { return Ok((None, None)) };
    let value = (!record.metadata.deleted)
        .then(|| serde_json::from_value(record.body))
        .transpose()
        .map_err(|e| e.to_string())?;
    Ok((Some(record.metadata.version), value))
}

pub async fn write(
    link: &Link,
    account: &AccountName,
    kind: &str,
    key: &str,
    expected: Option<u64>,
    change: &impl Serialize,
) -> Result<u64, String> {
    let body = serde_json::to_value(change).map_err(|e| e.to_string())?;
    let req = Request::Write { kind: kind.into(), key: key.into(), expected, body };
    match link.account_records(account, req).await? {
        Response::Written { metadata } => Ok(metadata.version),
        Response::Conflict { .. } => Err("the background task changed on another computer".into()),
        _ => Err("the hub did not confirm the background task".into()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub account: HubAccount,
    pub opened: jiff::Timestamp,
    pub version: u64,
    pub settings: Settings,
}

impl Assignment {
    /// A stale view never authorizes sending data to a model provider.
    pub fn computer(&self, link: &Link) -> Option<MachineName> {
        let view = link.view();
        let name = &self.account.account;
        if link.hub() != &self.account.hub
            || !link.view_current()
            || !view.background_codex
            || !view.account(name).is_some_and(|a| !a.locked && a.opened == self.opened)
            || !memories::private(&view, name, &view.me)
        {
            return None;
        }
        memories::runner(&view, name, self.settings.runner.worker()).map(|m| m.name.clone())
    }

    pub fn here(&self, link: &Link) -> bool {
        self.computer(link).is_some_and(|m| link.view().is_me(&m))
    }
}

pub async fn assignment(link: &Link, account: &AccountName, role: Role) -> Result<Option<Assignment>, String> {
    let view = link.view();
    if !view.background_codex || !memories::private(&view, account, &view.me) {
        return Ok(None);
    }
    let opened = view.account(account).ok_or("the account changed")?.opened;
    let (version, settings) = read::<Settings>(link, account, SETTINGS, role.key()).await?;
    let (Some(version), Some(settings)) = (version, settings.filter(|s| s.on)) else { return Ok(None) };
    settings.runner.validate()?;
    let assignment = Assignment {
        account: HubAccount { hub: link.hub().clone(), account: account.clone() },
        opened,
        version,
        settings,
    };
    Ok(assignment.computer(link).map(|_| assignment))
}

/// The machine hosting a conversation may work on behalf of a different
/// account. The hub discloses only the destination of its review request.
pub async fn reviewer(
    link: &Link,
    account: &AccountName,
) -> Result<Option<fastctx_types::background::ReviewTarget>, String> {
    if !link.view().background_codex {
        return Ok(None);
    }
    read(link, account, SETTINGS, fastctx_types::background::REVIEW_TARGET).await.map(|(_, r)| r)
}

pub(crate) async fn missing(
    link: &Link,
    account: &AccountName,
    settings: u64,
) -> Result<Vec<fastctx_types::account_records::Metadata>, String> {
    let mut result = Vec::new();
    let mut after = None;
    loop {
        let request = Request::SummaryWork { settings, after: after.clone(), only: None };
        let Response::Listed { entries } = link.account_records(account, request).await? else {
            return Err("the hub did not return the pending plan revisions".into());
        };
        let complete = entries.len() < fastctx_types::background::WORK_PAGE;
        if !complete {
            let next = entries.last().map(|e| e.key.clone());
            if next <= after {
                return Err("the plan listing did not advance".into());
            }
            after = next;
        }
        result.extend(entries);
        if complete {
            return Ok(result);
        }
    }
}

pub async fn pending(
    link: &Link,
    duty: &Assignment,
    key: &fastctx_types::ResidentId,
    version: u64,
) -> Result<bool, String> {
    let request = Request::SummaryWork { settings: duty.version, after: None, only: Some(key.clone()) };
    let Response::Listed { entries } = link.account_records(&duty.account.account, request).await? else {
        return Err("the hub did not confirm the pending plan revision".into());
    };
    Ok(entries.iter().any(|e| e.key == key.as_str() && e.version == version && !e.deleted))
}
