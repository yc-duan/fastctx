//! The machines this computer's accounts work on, as the machines place
//! lists them: this computer and the accounts' own first, each group of
//! them after, then those others shared, then those only an agent's login
//! on them assists from.

use fastctx_types::access::{HubId, Written};
use fastctx_types::health::Strain;
use fastctx_types::town::MachineWho;
use fastctx_types::world::{MachineFacts, WorldNow};
use fastctx_types::{AccountName, HubName, MachineName};
use jiff::Timestamp;

use crate::reach;

/// How a machine is the accounts' here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Hold {
    /// One of their own.
    Mine,
    /// Shared with one of them whole.
    Shared,
    /// Theirs to work on otherwise, as the hub's administrator.
    Others,
    /// Only an agent's login on it assists one of them.
    Assist,
}

/// One machine as the list shows it.
#[derive(Clone, Debug)]
pub(super) struct Seat {
    pub name: MachineName,
    /// As the World is asked of it.
    pub written: Written,
    pub hub: HubName,
    pub hub_id: HubId,
    /// The start of its key, as its hub tells it: the machine through a
    /// rename.
    pub key: Option<String>,
    pub here: bool,
    pub online: bool,
    /// When it connected, online; when it was last seen, away.
    pub since: Option<Timestamp>,
    pub owner: Option<AccountName>,
    pub group: Option<String>,
    pub hold: Hold,
    pub managed: bool,
    pub strain: Option<Strain>,
    pub facts: Option<MachineFacts>,
    /// How many agents work or wait on it, where its owner is told.
    pub working: u32,
    /// The network's hub runs on it.
    pub hub_machine: bool,
}

impl Seat {
    /// Whether it wants a look: stuck or strained.
    pub fn troubled(&self) -> bool {
        self.online && self.strain.is_some()
    }
}

/// A run of machines listed together, under a title.
#[derive(Clone, Debug)]
pub(super) struct Section {
    pub title: String,
    /// Indices of `Roster::seats`, in the order drawn.
    pub seats: Vec<usize>,
    /// Drawn as a grid, a cell a machine, where there are many.
    pub grid: bool,
}

pub(super) struct Roster {
    pub seats: Vec<Seat>,
    pub sections: Vec<Section>,
}

/// Where a section is drawn as a grid: more machines than fit a screen as
/// lines.
const GRID_FROM: usize = 12;

impl Roster {
    /// The machines `world` tells, sectioned; `mine` and `assisting` title
    /// the sections that are not a group or an owner.
    pub fn of(world: &WorldNow, mine: &str, assisting: &str) -> Self {
        let mut seats: Vec<Seat> = Vec::new();
        let working = |name: &MachineName| {
            world
                .who
                .machines
                .iter()
                .find_map(|who| match who {
                    MachineWho::Answered { reply, .. } if reply.machine == *name => Some(reply.busy.unwrap_or(0)),
                    _ => None,
                })
                .unwrap_or(0)
        };
        for nodes in &world.nodes.hubs {
            let accounts = world.accounts.hubs.iter().find(|hub| hub.hub == nodes.hub);
            let member = |name: &MachineName| accounts.and_then(|hub| hub.members.iter().find(|m| m.name == *name));
            let hub_machine = |name: &MachineName| accounts.and_then(|hub| hub.hub_machine.as_ref()) == Some(name);
            if nodes.home.is_some() && !seats.iter().any(|seat| seat.here) {
                seats.push(Seat {
                    name: world.here.clone(),
                    written: Written::from(&world.here),
                    hub: nodes.name.clone(),
                    hub_id: nodes.hub.clone(),
                    key: member(&world.here).map(|m| m.key.clone()),
                    here: true,
                    online: true,
                    since: member(&world.here).and_then(|m| m.since),
                    owner: nodes.home.clone(),
                    group: member(&world.here).and_then(|m| m.group.clone()),
                    hold: Hold::Mine,
                    managed: false,
                    strain: None,
                    facts: world.nodes.facts.clone(),
                    working: working(&world.here),
                    hub_machine: hub_machine(&world.here),
                });
            }
            for node in &nodes.machines {
                let hands = node.rights.iter().any(|(_, rights)| rights.hands);
                let agents = node.rights.iter().any(|(_, rights)| rights.agents);
                let shared = accounts.is_some_and(|hub| {
                    hub.shares.iter().any(|share| share.machine == node.name && hub.logins.contains(&share.account))
                });
                let hold = if reach::owner(world, &node.name).is_some() {
                    Hold::Mine
                } else if shared {
                    Hold::Shared
                } else if hands {
                    Hold::Others
                } else if agents {
                    Hold::Assist
                } else {
                    continue;
                };
                let managed = member(&node.name).is_some_and(|m| m.managed);
                seats.push(Seat {
                    name: node.name.clone(),
                    written: Written::parse(&node.written).unwrap_or_else(|_| Written::from(&node.name)),
                    hub: nodes.name.clone(),
                    hub_id: nodes.hub.clone(),
                    key: member(&node.name).map(|m| m.key.clone()),
                    here: false,
                    online: node.online == Some(true),
                    since: node.since,
                    owner: node.owner.clone(),
                    group: node.group.clone().or_else(|| member(&node.name).and_then(|m| m.group.clone())),
                    hold,
                    managed,
                    strain: node.strain,
                    facts: node.facts.as_ref().ok().cloned(),
                    working: working(&node.name),
                    hub_machine: hub_machine(&node.name),
                });
            }
        }
        let sections = sections(&seats, mine, assisting);
        Self { seats, sections }
    }
}

/// The seats in sections: the accounts' own ungrouped, each of their
/// groups, others' machines by owner and group, those only assisting.
fn sections(seats: &[Seat], mine: &str, assisting: &str) -> Vec<Section> {
    let mut keyed: Vec<((u8, String), String, Vec<usize>)> = Vec::new();
    for (at, seat) in seats.iter().enumerate() {
        let owner = seat.owner.as_ref().map(ToString::to_string).unwrap_or_default();
        let (key, title) = match (seat.hold, &seat.group) {
            (Hold::Mine, None) => ((0, String::new()), mine.to_string()),
            (Hold::Mine, Some(group)) => ((1, group.clone()), group.clone()),
            (Hold::Shared | Hold::Others, None) => ((2, owner.clone()), owner.clone()),
            (Hold::Shared | Hold::Others, Some(group)) => {
                ((2, format!("{owner}\u{1}{group}")), format!("{owner} · {group}"))
            }
            (Hold::Assist, _) => ((3, String::new()), assisting.to_string()),
        };
        match keyed.iter_mut().find(|(one, _, _)| *one == key) {
            Some((_, _, ats)) => ats.push(at),
            None => keyed.push((key, title, vec![at])),
        }
    }
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    keyed
        .into_iter()
        .map(|(_, title, mut ats)| {
            let grid = ats.len() >= GRID_FROM;
            // In a grid each machine keeps its place by name; in lines this
            // computer comes first, then those online.
            ats.sort_by(|a, b| {
                let (a, b) = (&seats[*a], &seats[*b]);
                let rank = |seat: &Seat| if grid { 0 } else { u8::from(!seat.here) + 2 * u8::from(!seat.online) };
                rank(a).cmp(&rank(b)).then_with(|| natural(&a.written.to_string(), &b.written.to_string()))
            });
            Section { title, seats: ats, grid }
        })
        .collect()
}

/// Names in the order people count them: `A2` before `A10`.
pub(super) fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |text: &str| -> Vec<(String, u64)> {
        let mut parts = Vec::new();
        let mut word = String::new();
        let mut digits = String::new();
        for c in text.chars() {
            if c.is_ascii_digit() {
                digits.push(c);
            } else {
                if !digits.is_empty() {
                    parts.push((std::mem::take(&mut word), digits.parse().unwrap_or(0)));
                    digits.clear();
                }
                word.push(c);
            }
        }
        parts.push((word, digits.parse().unwrap_or(0)));
        parts
    };
    split(a).cmp(&split(b))
}
