//! Reports belong to the connection and membership that sent them.
//! Resolve neither from a reused machine name after a blocking write.

use crate::{Hub, Session};
use fastctx_net::sign::PublicKey;
use fastctx_types::MachineName;

pub(super) struct Reporter<'a> {
    pub name: &'a MachineName,
    pub key: PublicKey,
    pub generation: u64,
}

impl Reporter<'_> {
    pub fn matches(&self, active: Option<&Session>) -> bool {
        active.is_some_and(|connection| connection.key == self.key && connection.generation == self.generation)
    }

    pub fn registered(&self, hub: &Hub) -> bool {
        hub.store().indexed().by_key(&self.key).is_some_and(|member| member.name == *self.name)
    }

    pub fn current(&self, hub: &Hub) -> bool {
        self.matches(hub.sessions().get(self.name)) && self.registered(hub)
    }
}
