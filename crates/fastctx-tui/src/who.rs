//! An agent as the user sees it: named by who it is,
//! "Codex · laptop", with how it came and what it is doing, in the same
//! facts `fastctx w` gives and nothing more.

use fastctx_client::town::{MachineState, busy};
use fastctx_types::access::{Acting, HubId};
use fastctx_types::residents::{Activity, Origin};
use fastctx_types::town::{MachineWho, ResidentNow, RunningJob};
use fastctx_types::world::{LinkState, NodesReply};
use fastctx_types::{AccountName, Address, HubName, MachineName};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::text;

/// "Codex · laptop".
pub fn name(ctx: &Ctx, agent: &str, machine: &MachineName) -> String {
    format!("{} · {machine}", ctx.words.agent(agent))
}

pub fn resident_name(ctx: &Ctx, resident: &ResidentNow) -> String {
    name(ctx, resident.about.host.agent.as_str(), &resident.about.machine)
}

/// A chosen title takes precedence over the task a colleague started with.
pub fn talk_name(resident: &ResidentNow) -> String {
    let now = resident.now.as_ref();
    let task = match &resident.about.origin {
        Origin::Colleague { label, .. } => Some(label.as_str()),
        Origin::User => None,
    };
    [now.and_then(|n| n.title.as_deref()), task, now.and_then(|n| n.first_words.as_deref())]
        .into_iter()
        .flatten()
        .map(text::first_line)
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| resident.about.id.to_string())
}

/// The fewest cells a conversation's name keeps in a list before the
/// column of its agent gives way.
const NAME_ROOM: usize = 24;

/// Each conversation's agent, with its machine where they are on more than
/// one, filled out to one width with the gap after it, so that what
/// follows lines up. `room` is what a name and this column share: where
/// the names would keep fewer than [`NAME_ROOM`] cells, the column gives
/// way and each is empty.
pub fn agent_column(ctx: &Ctx, residents: &[&ResidentNow], room: usize) -> Vec<String> {
    let machines: std::collections::HashSet<&MachineName> =
        residents.iter().map(|resident| &resident.about.machine).collect();
    let said: Vec<String> = residents
        .iter()
        .map(|resident| {
            let agent = ctx.words.agent(resident.about.host.agent.as_str());
            if machines.len() > 1 { format!("{agent} · {}", resident.about.machine) } else { agent }
        })
        .collect();
    let cells = said.iter().map(|one| text::width(one)).max().unwrap_or(0);
    if room.saturating_sub(cells + 3) < NAME_ROOM {
        return vec![String::new(); residents.len()];
    }
    said.iter().map(|one| format!("{}   ", text::padded(one, cells))).collect()
}

/// A resident known only by its address: its agent is the start of its id.
pub fn address_name(ctx: &Ctx, address: &Address) -> String {
    let agent = address.resident.as_str().split('-').next().unwrap_or_default();
    name(ctx, agent, &address.machine)
}

/// Include archived colleagues in the confirmation, even when the list is filtered.
pub fn asked(ctx: &Ctx, requester: &Address) -> usize {
    let Some(world) = &ctx.world else { return 0 };
    world
        .who
        .machines
        .iter()
        .filter_map(|machine| match machine {
            MachineWho::Answered { reply, .. } => Some(&reply.residents),
            _ => None,
        })
        .flatten()
        .filter(|row| matches!(&row.about.origin, Origin::Colleague { asked_by, .. } if asked_by == requester))
        .count()
}

/// A requester takes its colleagues with it. Don't independently submit
/// those deletions, but keep a colleague selected without its requester.
pub fn deletion_roots(selected: &[&ResidentNow]) -> Vec<Address> {
    let parents: std::collections::HashSet<_> = selected
        .iter()
        .filter(|r| matches!(r.about.origin, Origin::User))
        .map(|r| fastctx_client::town::address(r))
        .collect();
    selected
        .iter()
        .filter(|r| !matches!(&r.about.origin, Origin::Colleague { asked_by, .. } if parents.contains(asked_by)))
        .map(|r| fastctx_client::town::address(r))
        .collect()
}

/// The conversation at `address` as the World last told it.
pub fn standing<'a>(ctx: &'a Ctx, address: &Address) -> Option<&'a ResidentNow> {
    let world = ctx.world.as_ref()?;
    world.who.machines.iter().find_map(|machine| match machine {
        MachineWho::Answered { reply, .. } => reply
            .residents
            .iter()
            .find(|resident| resident.about.id == address.resident && resident.about.machine == address.machine),
        _ => None,
    })
}

/// The single account the conversation at `address` works for, by its
/// hub's name: the one it was opened for, or the one logged in on this
/// computer where it works for those. None where that is not one account
/// this computer is logged in to.
pub fn account_of(ctx: &Ctx, address: &Address) -> Option<(HubName, AccountName)> {
    let world = ctx.world.as_ref()?;
    let resident = standing(ctx, address)?;
    let accounts: Vec<(HubId, AccountName)> = match &resident.about.acting {
        Acting::Accounts { accounts } => accounts.iter().map(|one| (one.hub.clone(), one.account.clone())).collect(),
        Acting::Here => world
            .accounts
            .hubs
            .iter()
            .flat_map(|hub| hub.logins.iter().map(|account| (hub.hub.clone(), account.clone())))
            .collect(),
    };
    let [(hub, account)] = accounts.as_slice() else { return None };
    let hub = world.accounts.hubs.iter().find(|one| one.hub == *hub)?;
    hub.logins.contains(account).then(|| (hub.name.clone(), account.clone()))
}

/// The mark before an agent: busy breathes, idle is open, asleep is faint.
pub fn mark(ctx: &Ctx, resident: &ResidentNow) -> Span<'static> {
    let activity = resident.now.as_ref().map(|now| now.activity);
    if busy(resident) && !resident.turn_queued {
        Span::styled("•", ctx.look.faded(Role::Alive, ctx.breath))
    } else if resident.moved.is_some() || !resident.here || activity == Some(Activity::Asleep) {
        Span::styled("◦", ctx.look.text(Role::Faint))
    } else {
        Span::styled("◦", ctx.look.text(Role::Muted))
    }
}

/// Its first line: who it is and how it came; on the right, how long it has
/// been here or where it went.
pub fn first_line(ctx: &Ctx, resident: &ResidentNow) -> (Line<'static>, Line<'static>) {
    let words = &ctx.words;
    let mut spans = vec![
        mark(ctx, resident),
        Span::raw("  "),
        Span::styled(resident_name(ctx, resident), ctx.look.text(Role::Text).add_modifier(Modifier::BOLD)),
    ];
    let origin = match &resident.about.origin {
        Origin::User => words.opened_by_you().to_string(),
        Origin::Colleague { asked_by, label } => {
            format!("{}{}", words.asked_by(&address_name(ctx, asked_by)), words.quoted(label))
        }
    };
    spans.push(Span::styled(format!("   {origin}"), ctx.look.text(Role::Muted)));
    let right = match (&resident.moved, resident.now.as_ref().map(|now| now.activity)) {
        (Some(moved), _) => words.moved_to(moved.to.as_ref().map(|town| town.as_str())),
        (None, Some(Activity::Asleep)) => words.asleep().to_string(),
        (None, _) if resident.here => words.here_for(&words.since(resident.about.born_at, ctx.now)),
        (None, _) => words.left().to_string(),
    };
    (Line::from(spans), Line::from(Span::styled(right, ctx.look.text(Role::Faint))))
}

/// Its second line: its state as its host reports it, what it is doing or
/// did last, and anything wrong.
pub fn second_line(ctx: &Ctx, resident: &ResidentNow, job: Option<&RunningJob>) -> Line<'static> {
    let words = &ctx.words;
    let look = &ctx.look;
    let mut spans = vec![Span::raw("   ")];
    let mut parts: Vec<Span<'static>> = Vec::new();
    if let Some(now) = &resident.now {
        let since = words.since(now.since, ctx.now);
        parts.push(match now.activity {
            _ if resident.turn_queued => Span::styled(words.waiting_for_slot(), look.text(Role::Muted)),
            Activity::Busy if now.waiting_for_user => Span::styled(words.waiting_for_user(), look.text(Role::Alive)),
            Activity::Busy => Span::styled(format!("{} {since}", words.busy()), look.text(Role::Alive)),
            Activity::Idle => Span::styled(format!("{} {since}", words.idle()), look.text(Role::Muted)),
            Activity::Asleep => Span::styled(format!("{} {since}", words.asleep()), look.text(Role::Faint)),
        });
        if now.desk {
            parts.push(Span::styled(words.using_desk().to_string(), look.text(Role::Muted)));
        }
    }
    parts.push(match (job, &resident.last_action) {
        (Some(job), _) => Span::styled(
            format!(
                "{}{}{}",
                words.running_for(job.machine.as_str(), &words.since(job.started_at, ctx.now)),
                words.colon(),
                text::first_line(&job.command)
            ),
            look.text(Role::Muted),
        ),
        (None, Some(action)) => Span::styled(
            format!(
                "{} {} {} → {}",
                words.ago(action.at, ctx.now),
                action.hand,
                text::first_line(&action.what),
                action.result
            ),
            look.text(Role::Muted),
        ),
        (None, None) => Span::styled(words.no_actions().to_string(), look.text(Role::Faint)),
    });
    for (index, part) in parts.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ·  ", look.text(Role::Faint)));
        }
        spans.push(part);
    }
    if let Some(trouble) = resident.now.as_ref().and_then(|now| now.trouble.as_ref()) {
        spans.push(Span::styled(
            format!("    ! {}{}", words.troubled(), words.aside(&words.ago(trouble.at, ctx.now))),
            look.text(Role::Caution),
        ));
    }
    Line::from(spans)
}

/// Each machine asked, and whether it answered.
pub fn machines_line(ctx: &Ctx, machines: &[MachineState]) -> Line<'static> {
    let words = &ctx.words;
    let mut spans = Vec::new();
    for (index, state) in machines.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("     "));
        }
        match state {
            MachineState::Answered(machine) => {
                spans.push(Span::styled("• ", ctx.look.text(Role::Alive)));
                spans.push(Span::styled(machine.to_string(), ctx.look.text(Role::Text)));
            }
            MachineState::Offline { machine, since } => {
                spans.push(Span::styled("◦ ", ctx.look.text(Role::Faint)));
                spans.push(Span::styled(machine.to_string(), ctx.look.text(Role::Muted)));
                let offline = match since {
                    Some(since) => words.offline_since(&crate::words::clock(*since, ctx.now)),
                    None => words.offline().to_string(),
                };
                spans.push(Span::styled(format!("  {offline}"), ctx.look.text(Role::Faint)));
            }
            MachineState::NoAnswer { machine, .. } => {
                spans.push(Span::styled("! ", ctx.look.text(Role::Caution)));
                spans.push(Span::styled(machine.to_string(), ctx.look.text(Role::Muted)));
                spans.push(Span::styled(format!("  {}", words.no_answer()), ctx.look.text(Role::Caution)));
            }
        }
    }
    Line::from(spans)
}

/// This machine, and how its link to the hub stands.
pub fn link_line(ctx: &Ctx, nodes: Option<&NodesReply>) -> Line<'static> {
    let words = &ctx.words;
    let Some(nodes) = nodes else { return Line::default() };
    // The hubs taken together: online when one is, and why not otherwise.
    let links: Vec<&LinkState> = nodes.hubs.iter().map(|hub| &hub.link).collect();
    let (state, role) = if links.is_empty() {
        (words.alone().to_string(), Role::Muted)
    } else if links.iter().any(|link| matches!(link, LinkState::Online { .. })) {
        (words.hub_online().to_string(), Role::Muted)
    } else if links.iter().any(|link| matches!(link, LinkState::Connecting { .. })) {
        (words.connecting().to_string(), Role::Caution)
    } else {
        (words.hub_stopped().to_string(), Role::Wrong)
    };
    let mut spans = vec![Span::styled(nodes.machine.to_string(), ctx.look.text(Role::Muted))];
    if !links.is_empty() {
        let mut machines: Vec<&fastctx_types::MachineName> =
            nodes.hubs.iter().flat_map(|hub| hub.machines.iter().map(|machine| &machine.name)).collect();
        machines.sort();
        machines.dedup();
        spans.push(Span::styled(format!("  ·  {}", words.machine_count(machines.len())), ctx.look.text(Role::Faint)));
    }
    spans.push(Span::styled(format!("  ·  {state}"), ctx.look.text(role)));
    Line::from(spans)
}
