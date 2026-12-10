//! The machines of an account's hub its MCP servers may be kept on, as this
//! computer sees them: where commands may run for the account, which are
//! its own computers (the only ones a server reached through a machine is
//! kept on), and the order they are shown in.

use fastctx_types::access::{Rights, Written};
use fastctx_types::{AccountName, MachineName};

use super::Who;
use crate::app::Ctx;

#[derive(Clone, Debug)]
pub(super) struct Spot {
    pub name: MachineName,
    /// As the World is asked of it.
    pub written: Written,
    pub here: bool,
    pub online: bool,
    /// One of the account's own computers.
    pub own: bool,
    /// Shared with the account whole.
    pub shared: bool,
    /// Commands may run on it for the account.
    pub hands: bool,
    pub windows: bool,
}

impl Spot {
    /// This computer first, then the account's own, those shared with it
    /// and the rest; those away after all that answer.
    pub fn rank(&self) -> u8 {
        if self.here {
            return 0;
        }
        let hold = if self.own {
            1
        } else if self.shared {
            2
        } else {
            3
        };
        if self.online { hold } else { hold + 4 }
    }

    /// Whether it answers now.
    pub fn usable(&self) -> bool {
        self.here || self.online
    }

    /// Its name as shown, with what says where it is.
    pub fn shown(&self, here: &str, away: &str) -> String {
        if self.here {
            format!("{} · {here}", self.written)
        } else if !self.online {
            format!("{} · {away}", self.written)
        } else {
            self.written.to_string()
        }
    }
}

/// The machines of `who`'s hub, this computer among them where it is one
/// there; a managed machine, whose agents work for no one, is left out.
pub(super) fn spots(ctx: &Ctx, who: &Who) -> Vec<Spot> {
    let Some(world) = &ctx.world else { return Vec::new() };
    let Some(nodes) = world.nodes.hubs.iter().find(|hub| hub.hub == who.id) else { return Vec::new() };
    let accounts = world.accounts.hubs.iter().find(|hub| hub.hub == who.id);
    let left_out = |name: &MachineName| {
        accounts.is_some_and(|hub| {
            hub.members.iter().any(|member| member.name == *name && (member.managed || !member.kind.is_computer()))
        })
    };
    let shared = |name: &MachineName| {
        accounts
            .is_some_and(|hub| hub.shares.iter().any(|share| share.machine == *name && share.account == who.account))
    };
    let hands = |rights: &[(AccountName, Rights)]| {
        rights.iter().any(|(account, rights)| *account == who.account && rights.hands)
    };
    let mut spots = Vec::new();
    // This computer is told apart from the hub's other machines; a node
    // that tells no rights for it is an older one, which lets its logins
    // work on it.
    if nodes.home.is_some() {
        spots.push(Spot {
            name: world.here.clone(),
            written: Written::from(&world.here),
            here: true,
            online: true,
            own: nodes.home.as_ref() == Some(&who.account),
            shared: false,
            hands: nodes.here.is_empty() || hands(&nodes.here),
            windows: world.nodes.facts.as_ref().is_some_and(|facts| facts.os == "windows"),
        });
    }
    for node in &nodes.machines {
        if left_out(&node.name) {
            continue;
        }
        spots.push(Spot {
            name: node.name.clone(),
            written: Written::parse(&node.written).unwrap_or_else(|_| Written::from(&node.name)),
            here: false,
            online: node.online == Some(true),
            own: node.owner.as_ref() == Some(&who.account),
            shared: shared(&node.name),
            hands: hands(&node.rights),
            windows: node.facts.as_ref().is_ok_and(|facts| facts.os == "windows"),
        });
    }
    spots.sort_by(|a, b| a.rank().cmp(&b.rank()).then_with(|| a.written.to_string().cmp(&b.written.to_string())));
    spots
}
