//! Whether a conversation may ask the World what the user at a screen may
//! (`design-2` §7, 同权): a conversation asks for the accounts it works for,
//! never for another account logged in on the same machine; of a machine as
//! a whole, only where an account it works for holds that machine, and on
//! one, where such an account may work there, as the person is judged; and
//! it asks on the machine it lives on, whose node reaches the others. A
//! colleague, which another conversation asked, acts on itself alone. A few
//! are the person's alone: a sealed conversation's archive read, the user's
//! own goal control, and the panes of the app itself.

use super::caller::{self, Caller};
use crate::Node;
use fastctx_types::access::{Acting, HubAccount, Written};
use fastctx_types::ipc::{Failure, Peer};
use fastctx_types::{AccountName, HubName, MachineName};

/// What a call is of, for whether a conversation may ask it.
pub(crate) enum Of<'a> {
    /// The account named, of the hub named: one the caller works for.
    Account { hub: Option<&'a HubName>, account: Option<&'a AccountName> },
    /// An account named by its network's id: one the caller works for.
    Serving(&'a HubAccount),
    /// A machine as a whole: this computer, named or not, where an account
    /// the caller works for is its owner, the person at its screen; another
    /// where such an account holds it, asked there as that account.
    Machine(Option<&'a Written>),
    /// Working on a machine, as how it is doing, its folders and its
    /// updates ask: this computer or another where an account the caller
    /// works for may work, as the machine asked judges the person (the
    /// network's super administrator may on its members' machines).
    Work(Option<&'a Written>),
    /// A conversation: the caller itself; one of this machine working for an
    /// account of the caller's, or any of this machine where such an account
    /// owns it; one elsewhere, which that machine judges, asked as the
    /// caller's accounts.
    Conversation { resident: &'a fastctx_types::ResidentId, machine: Option<&'a Written> },
    /// The person at a screen alone, for the reason said.
    Person(&'static str),
}

/// Whom the caller works for, where it may ask what `of` names: what every
/// call it makes on is to carry, so that nothing is done as another account
/// logged in here.
pub(crate) fn acting(node: &Node, peer: &Peer, of: Of<'_>) -> Result<Acting, Failure> {
    let caller = may(node, peer, of)?;
    Ok(crate::around::acting_of(node, &caller))
}

/// Who asks, where they may ask it.
pub(crate) fn may(node: &Node, peer: &Peer, of: Of<'_>) -> Result<Caller, Failure> {
    let caller = caller::of(node, peer)?;
    let asker = match &caller {
        Caller::User => return Ok(caller),
        Caller::Session(agent) => {
            return Err(Failure::new(format!(
                "a {agent} session's own shell runs this; only the user speaks as the user"
            )));
        }
        Caller::Resident(address) => address.clone(),
    };
    residing(node, &asker)?;
    let acting = crate::around::acting_of(node, &caller);
    // A colleague does the work it was asked; the account's settings, its
    // machines and its other conversations are for those that work for it.
    let colleague = crate::voice::asker_of(node, &asker.resident).is_some();
    let refusal = match of {
        Of::Person(why) => Some(why.to_string()),
        Of::Conversation { resident, machine }
            if colleague && !(*resident == asker.resident && machine.is_none_or(|machine| node.is_here(machine))) =>
        {
            Some("a colleague acts on itself alone; another conversation is for those that work for its account".to_string())
        }
        Of::Account { .. } | Of::Serving(_) | Of::Machine(_) | Of::Work(_) if colleague => Some(
            "a colleague does the work it was asked; the account's settings and machines are for the conversations that work for it"
                .to_string(),
        ),
        Of::Account { hub, account } => (!works_for(node, &acting, hub, account))
            .then(|| "a conversation acts only for the account it works for".to_string()),
        Of::Serving(account) => (!node.serves(&acting, &account.hub, &account.account))
            .then(|| "a conversation acts only for the account it works for".to_string()),
        Of::Machine(target) if target.is_none_or(|target| node.is_here(target)) => (!owns_here(node, &acting))
            .then(|| "a conversation acts for this computer as a whole only where the account it works for owns it".to_string()),
        Of::Machine(target) => (!holds(node, &acting, target))
            .then(|| "a conversation acts for a machine as a whole only where the account it works for holds it".to_string()),
        Of::Work(target) => (!works_on(node, &acting, target))
            .then(|| "a conversation works on a machine only where the account it works for may".to_string()),
        Of::Conversation { resident, machine } => {
            let here = machine.is_none_or(|machine| node.is_here(machine));
            let mine = here && node.residents.about(resident).is_some();
            let itself = *resident == asker.resident && here;
            // One elsewhere is judged where it lives, the call carrying the
            // caller's accounts alone (`crate::management`, `crate::control`).
            // One here, only where the caller's account reads it: owning the
            // computer gives no way into another account's conversation.
            let allowed = itself || !mine || serves_same(node, &acting, resident) || reads(node, &acting, resident);
            (!allowed).then(|| {
                "a conversation acts on another only where the account it works for reads it: one of that account's, or one born of a machine shared whole that it holds"
                    .to_string()
            })
        }
    };
    match refusal {
        None => Ok(caller),
        Some(why) => Err(Failure::refused(format!("{} runs this: {why}", asker.resident))),
    }
}

/// Whether the conversation `asker` asks on the machine it lives on, where
/// it is known whether another conversation asked it; the node there
/// reaches the others.
pub(crate) fn residing(node: &Node, asker: &fastctx_types::Address) -> Result<(), Failure> {
    if node.is_me(&asker.machine) {
        return Ok(());
    }
    Err(Failure::refused(format!(
        "{} runs this on {}: a conversation asks it on the machine it lives on, {}",
        asker.resident,
        node.machine(),
        asker.machine
    )))
}

/// The account a call is for, as the caller may name it: for a
/// conversation, the one it works for, which a name must match; for the
/// user, as named, or by none in a network as `person`. Named by none on a
/// computer in no network, it is that computer's own.
pub(crate) fn account(
    node: &Node,
    peer: &Peer,
    hub: Option<HubName>,
    account: Option<AccountName>,
) -> Result<(Caller, Option<HubName>, Option<AccountName>), Failure> {
    let own = account.is_none() && !node.connected_anywhere();
    let of = if own { Of::Machine(None) } else { Of::Account { hub: hub.as_ref(), account: account.as_ref() } };
    let caller = may(node, peer, of)?;
    if account.is_some() || own {
        return Ok((caller, hub, account));
    }
    let (link, account) = match &caller {
        // Named by none, it is the conversation's own account, never one
        // this machine is logged in to besides.
        Caller::Resident(_) => crate::profile::scope(node, &caller, hub.as_ref(), None)?,
        Caller::User => person(node, hub.as_ref())?,
        Caller::Session(_) => return Ok((caller, hub, None)),
    };
    Ok((caller, Some(link.hub_name()), Some(account)))
}

/// The account the person at this computer asks as, naming none in a
/// network: its owner where the owner is logged in here, else its one login
/// there, as the command line chooses for the account's other settings.
pub(crate) fn person(
    node: &Node,
    hub: Option<&HubName>,
) -> Result<(std::sync::Arc<fastctx_net::link::Link>, AccountName), Failure> {
    let owners: Vec<_> = crate::user_files::owned(node)
        .into_iter()
        .filter(|(link, ..)| hub.is_none_or(|hub| link.hub_name() == *hub))
        .map(|(link, account, _)| (link, account))
        .collect();
    match <[_; 1]>::try_from(owners) {
        Ok([owner]) => Ok(owner),
        Err(_) => crate::profile::scope(node, &Caller::User, hub, None),
    }
}

/// What a conversation may not do to a conversation, whatever it may do to
/// it otherwise: set a goal, the user's alone (`goals`), through the World or
/// its host's own command; and a colleague forking itself, whose fork would
/// be born no colleague.
pub(crate) fn control_allowed(
    node: &Node,
    peer: &Peer,
    control: &fastctx_types::session::control::Control,
) -> Result<(), Failure> {
    use fastctx_types::session::control::Control;
    let Ok(Caller::Resident(asker)) = caller::of(node, peer) else { return Ok(()) };
    let goal = match control {
        Control::Goal { .. } => true,
        Control::Command { name, .. } => name.trim_start_matches('/').eq_ignore_ascii_case("goal"),
        _ => false,
    };
    if goal {
        return Err(Failure::refused(format!(
            "{} runs this: a goal is set by the user; a conversation sets itself one or marks its own with fastctx goal",
            asker.resident
        )));
    }
    // A fork is a conversation of the account's own, whether asked for as
    // one or through the host's command.
    let fork = match control {
        Control::Fork { .. } => true,
        Control::Command { name, .. } => {
            matches!(name.trim_start_matches('/').to_ascii_lowercase().as_str(), "fork" | "branch")
        }
        _ => false,
    };
    if fork && crate::voice::asker_of(node, &asker.resident).is_some() {
        return Err(Failure::refused(format!("{} runs this: a colleague does not fork", asker.resident)));
    }
    Ok(())
}

/// Whether an account `acting` works for owns this computer on every
/// network it is in: what is one for all of them, such as its name, is
/// its owners'.
pub(crate) fn owns_everywhere(node: &Node, acting: &Acting) -> bool {
    node.links().into_iter().all(|link| {
        let view = link.view();
        let owner = view.me().and_then(|member| member.home.clone());
        owner.is_some_and(|owner| node.accounts_on(&link, acting).contains(&owner))
    })
}

/// Whether an account `acting` works for reads the conversation `resident`
/// of this computer, as its records are read (`crate::record_ownership`).
fn reads(node: &Node, acting: &Acting, resident: &fastctx_types::ResidentId) -> bool {
    accounts(node, acting)
        .iter()
        .any(|account| crate::record_ownership::resident(node, resident, &account.hub, &account.account))
}

/// The accounts `acting` works for on the networks this computer is in:
/// those named, or, for the user here, every one logged in here.
fn accounts(node: &Node, acting: &Acting) -> Vec<HubAccount> {
    node.links()
        .into_iter()
        .flat_map(|link| {
            let hub = link.membership().id.clone();
            node.accounts_on(&link, acting).into_iter().map(move |account| HubAccount { hub: hub.clone(), account })
        })
        .collect()
}

/// The account a conversation `caller` opens another for: the one named,
/// which it must work for, or else the only one it works for.
pub(crate) fn opening(node: &Node, caller: &Caller, named: Option<HubAccount>) -> Result<Option<HubAccount>, Failure> {
    let acting = crate::around::acting_of(node, caller);
    let mut theirs = Vec::new();
    for link in node.links() {
        let hub = link.membership().id.clone();
        theirs.extend(
            node.accounts_on(&link, &acting).into_iter().map(|account| HubAccount { hub: hub.clone(), account }),
        );
    }
    match (named, theirs.as_slice()) {
        (Some(named), _) if theirs.contains(&named) => Ok(Some(named)),
        (Some(_), _) => Err(Failure::refused("a conversation opens another only for the account it works for")),
        (None, []) if !node.connected_anywhere() => Ok(None),
        (None, [only]) => Ok(Some(only.clone())),
        (None, []) => Err(Failure::refused("this conversation works for no account here")),
        (None, _) => Err(Failure::not_run("choose the account the new conversation works for")),
    }
}

/// Whether `acting` works for `account` of `hub`, or for one where none is
/// named.
fn works_for(node: &Node, acting: &Acting, hub: Option<&HubName>, account: Option<&AccountName>) -> bool {
    node.links()
        .into_iter()
        .filter(|link| hub.is_none_or(|hub| link.hub_name() == *hub))
        .any(|link| node.accounts_on(&link, acting).iter().any(|name| account.is_none_or(|account| account == name)))
}

/// Whether an account `acting` works for owns this computer: the person at
/// its screen. In no network, a conversation its user opened there does.
fn owns_here(node: &Node, acting: &Acting) -> bool {
    let links = node.links();
    if links.is_empty() {
        return matches!(acting, Acting::Here);
    }
    links.into_iter().any(|link| {
        let view = link.view();
        let owner = view.me().and_then(|member| member.home.clone());
        owner.is_some_and(|owner| node.accounts_on(&link, acting).contains(&owner))
    })
}

/// Whether an account `acting` works for holds `target`, this machine where
/// none is named.
fn holds(node: &Node, acting: &Acting, target: Option<&Written>) -> bool {
    let links = node.links();
    if links.is_empty() {
        // A computer in no network is its user's alone: a conversation they
        // opened there acts for it as they do.
        return matches!(acting, Acting::Here) && target.is_none_or(|target| node.is_here(target));
    }
    links.into_iter().any(|link| {
        if target.is_some_and(|target| target.hub.as_ref().is_some_and(|hub| *hub != link.hub_name())) {
            return false;
        }
        let view = link.view();
        let machine: MachineName = match target {
            None => view.me.clone(),
            Some(target) => target.name.clone(),
        };
        node.accounts_on(&link, acting).iter().any(|account| view.holds(account, &machine))
    })
}

/// Whether an account `acting` works for may work on `target`, this machine
/// where none is named.
fn works_on(node: &Node, acting: &Acting, target: Option<&Written>) -> bool {
    let links = node.links();
    if links.is_empty() {
        return matches!(acting, Acting::Here) && target.is_none_or(|target| node.is_here(target));
    }
    links.into_iter().any(|link| {
        if target.is_some_and(|target| target.hub.as_ref().is_some_and(|hub| *hub != link.hub_name())) {
            return false;
        }
        let view = link.view();
        let machine: MachineName = match target {
            None => view.me.clone(),
            Some(target) => target.name.clone(),
        };
        node.accounts_on(&link, acting).iter().any(|account| view.rights(account, &machine).hands)
    })
}

/// Whether the conversation `resident` of this machine works for an account
/// `acting` works for.
fn serves_same(node: &Node, acting: &Acting, resident: &fastctx_types::ResidentId) -> bool {
    let Some(theirs) = crate::here::acting(node, resident) else { return false };
    if !node.connected_anywhere() {
        // Both the user's of a computer in no network.
        return matches!((&theirs, acting), (Acting::Here, Acting::Here));
    }
    let ours = accounts(node, acting);
    accounts(node, &theirs).iter().any(|one| ours.contains(one))
}
