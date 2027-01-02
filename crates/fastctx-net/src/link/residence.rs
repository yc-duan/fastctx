//! Resolve old conversation addresses for both nodes and independent devices.
//! A receipt may outlive its conversation. File-only pins never route a call.

use super::Link;
use fastctx_types::{
    AccountName, Address, ResidentId,
    access::{Acting, Written},
    ipc::Failure,
};
use std::sync::Arc;

impl Link {
    pub fn acting_accounts(&self, acting: &Acting) -> Vec<AccountName> {
        match acting {
            Acting::Here => self.view().me().map(|me| me.logins.iter().cloned().collect()).unwrap_or_default(),
            Acting::Accounts { accounts } => accounts
                .iter()
                .filter(|entry| entry.hub == self.membership().id)
                .map(|entry| entry.account.clone())
                .collect(),
        }
    }
}

fn unique(chosen: &mut Option<Written>, location: Written) -> Result<(), Failure> {
    if chosen.as_ref().is_some_and(|prior| *prior != location) {
        return Err(Failure::refused("the conversation has more than one location; specify the network"));
    }
    *chosen = Some(location);
    Ok(())
}

/// A live advertisement avoids a round trip but never grants a redirect.
/// Resolve only against a current directory and the caller's own records.
/// The destination still admits each request independently.
pub async fn conversation(
    links: &[Arc<Link>],
    acting: &Acting,
    id: &ResidentId,
    at: &Written,
) -> Result<Written, Failure> {
    let mut chosen = None;
    for link in links {
        if at.hub.as_ref().is_some_and(|hub| *hub != link.hub_name()) || !link.view_current() {
            continue;
        }
        let view = link.view();
        if !view.login_transfer || !view.shared_records {
            continue;
        }
        if view.member(&at.name).is_some_and(|member| member.online && link.reports_resident(&member.name, id)) {
            unique(&mut chosen, at.clone())?;
            continue;
        }
        let accounts = link.acting_accounts(acting);
        if accounts.is_empty() {
            continue;
        }
        let address = Address { machine: at.name.clone(), resident: id.clone() };
        let Ok((_, current)) = link.record_actor_among(&address, Some(&accounts)).await else { continue };
        if current.resident == *id && !view.same(&at.name, &current.machine) {
            unique(&mut chosen, Written { name: current.machine, hub: Some(link.hub_name()) })?;
        }
    }
    Ok(chosen.unwrap_or_else(|| at.clone()))
}

/// A surviving fork may retain a receipt whose original room no longer
/// exists. Do not change the signed receipt, only where it is presented.
pub async fn receipt(links: &[Arc<Link>], acting: &Acting, owner: &Address) -> Result<Written, Failure> {
    let regular = conversation(links, acting, &owner.resident, &Written::from(&owner.machine)).await?;
    if regular.name != owner.machine || regular.hub.is_some() {
        return Ok(regular);
    }
    let mut chosen = None;
    for link in links {
        let view = link.view();
        if !link.view_current() || !view.login_transfer || !view.shared_records {
            continue;
        }
        if view.member(&owner.machine).is_some_and(|m| m.online && link.reports_resident(&m.name, &owner.resident)) {
            return Ok(regular);
        }
        for account in link.acting_accounts(acting) {
            let Some(name) = link.inherited_at(&account, owner).await.map_err(Failure::not_run)? else { continue };
            unique(&mut chosen, Written { name, hub: Some(link.hub_name()) })?;
        }
    }
    Ok(chosen.unwrap_or(regular))
}
