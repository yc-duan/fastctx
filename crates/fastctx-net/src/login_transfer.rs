//! The public part of an offline handoff. A ticket identifies two specific
//! device registrations and one login. It never contains a host credential,
//! a transcript, or authority to create an assistance.
#[cfg(target_os = "linux")]
pub mod direct;
use crate::directory::{Directory, Member};
use crate::sign::{Digest, Domain, PublicKey, Signed};
use fastctx_types::{
    AccountName, AgentName, MachineName,
    access::{GrantId, HubId},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub name: MachineName,
    pub key: PublicKey,
    pub added: Timestamp,
}

impl From<&Member> for Endpoint {
    fn from(member: &Member) -> Self {
        Self { name: member.name.clone(), key: member.key, added: member.added }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub operation: String,
    pub version: String,
    pub hub: HubId,
    pub owner: AccountName,
    pub opened: Timestamp,
    pub source: Endpoint,
    pub target: Endpoint,
    pub agent: AgentName,
    /// The source's equivalent spellings, including None only for its default.
    pub homes: BTreeSet<Option<PathBuf>>,
    pub grants: BTreeSet<GrantId>,
    pub manifest: Digest,
}

pub fn valid_operation(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A room-specific release. This contains neither the conversation nor
/// any of the opener's settings. The hub compares the account generation
/// and the previous registered host before moving the address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Residence {
    pub operation: String,
    pub resident: fastctx_types::ResidentId,
    pub born_at: Timestamp,
    pub account: AccountName,
    pub opened: Timestamp,
    pub grant: Option<GrantId>,
    pub scope: String,
    /// Only former locations, not file names, content or read permission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inherited: Vec<fastctx_types::Address>,
}

impl Residence {
    pub fn key(hub: &HubId, account: &AccountName, id: &fastctx_types::ResidentId) -> String {
        let readers = fastctx_types::assets::Readers::Conversation { openers: vec![account.clone()], born_on: None };
        format!("{}{id}", readers.key_prefix(hub.as_str()))
    }
}

impl Ticket {
    pub fn residence(&self, proof: &Signed) -> Result<Residence, String> {
        let room: Residence = proof.open(&self.source.key, Domain::LoginResidence).map_err(|e| e.to_string())?;
        let expected = if room.account == self.owner {
            // A personal room uses the ordinary holder protocol for its
            // streams. Its signed residence proves only a change of address.
            room.scope.is_empty() && room.opened == self.opened && room.grant.is_none()
        } else {
            room.scope == Residence::key(&self.hub, &room.account, &room.resident)
        };
        if room.inherited.len() > 64
            || !room.inherited.windows(2).all(|w| w[0] < w[1])
            || room.inherited.iter().any(|a| a.resident == room.resident || a.resident.agent() != self.agent)
        {
            return Err("invalid inherited original locations".into());
        }
        if room.operation != self.operation || room.resident.agent() != self.agent || !expected {
            return Err("this is not a residence of the selected login".into());
        }
        Ok(room)
    }

    pub fn leaf(&self) -> String {
        format!("{}-{}", self.agent, self.operation)
    }

    pub fn check_home(&self, path: &Path) -> Result<(), String> {
        // This path is interpreted on Linux even by a hub on another OS.
        let name = path.to_str().ok_or("invalid destination home")?;
        if !name.starts_with('/')
            || !name.ends_with(&format!("/local-homes/{}", self.leaf()))
            || name[1..].split('/').any(|part| matches!(part, "" | "." | ".."))
            || name.contains(['\\', '\0'])
            || name.len() > 4096
        {
            return Err("the destination isn't the new private home for this transfer".into());
        }
        Ok(())
    }

    pub fn check(&self, hub: &HubId, directory: &Directory) -> Result<(), String> {
        if !valid_operation(&self.operation)
            || !matches!(self.agent.as_str(), "claude" | "codex")
            || self.source.key == self.target.key
            || self.source.name == self.target.name
            || &self.hub != hub
            || self.homes.is_empty()
            || self.homes.len() > 64
            || self.homes.iter().flatten().any(|p| !p.to_str().is_some_and(|p| p.starts_with('/') && p.len() <= 4096))
        {
            return Err("invalid login transfer or network".into());
        }
        let owner = directory.account(&self.owner).ok_or("the owner is no longer on this network")?;
        if owner.opened != self.opened || owner.locked || directory.is_visitor(&self.owner) {
            return Err("the login owner's account has changed or is unavailable".into());
        }
        for endpoint in [&self.source, &self.target] {
            let member = directory.member(&endpoint.name).ok_or("a machine in the handoff is missing")?;
            if &Endpoint::from(member) != endpoint
                || member.home.as_ref() != Some(&self.owner)
                || !member.is_machine()
                || member.managed
                || !member.logins.contains(&self.owner)
                || member.logins.len() != 1
                || directory.shares.iter().any(|row| directory.same(&row.machine, &member.name))
            {
                return Err(format!(
                    "{} must still be the same private computer of the same owner, with no whole-machine shares",
                    endpoint.name
                ));
            }
        }
        Ok(())
    }

    pub fn verified(offer: &Signed, hub: &HubId, directory: &Directory) -> Result<Self, String> {
        if offer.data.0.len() > 128 * 1024 {
            return Err("the login transfer ticket is too large".into());
        }
        let ticket: Ticket = offer.claim().map_err(|_| "invalid login transfer ticket")?;
        ticket.check(hub, directory)?;
        offer
            .verified(&ticket.source.key, Domain::LoginTransfer)
            .map_err(|_| "the source did not sign this login transfer")?;
        Ok(ticket)
    }
}
