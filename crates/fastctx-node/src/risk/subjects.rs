//! Whose use of which login a conversation is, and whether a pause holds
//! it. Unlike an allowance, of which one account's is enough to let a
//! conversation working for several in, one paused subject holds it. A
//! conversation is held by the login it was born in where that is named,
//! and by the directory it works in where it is not.

use crate::Node;
use fastctx_types::AgentName;
use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::residents::{About, BornAs};
use fastctx_types::risk::{Cause, Subject};
use std::path::Path;

/// A pause that holds a conversation: the account it holds, none where it
/// holds the machine's own use; and whether an event of Claude's safety
/// classifier paused it, not a holder.
pub(crate) struct Holding {
    pub(crate) account: Option<HubAccount>,
    pub(crate) event: bool,
}

/// The pause holding `about`'s turns on the login it is in.
pub(crate) fn holding(node: &Node, about: &About) -> Option<Holding> {
    let view = node.risk.view();
    if !view.any() {
        return None;
    }
    let dir = match &about.login {
        Some(_) => None,
        None => Some(crate::usage::login_dir(node, about)?),
    };
    let agent = &about.host.agent;
    subjects(node, &about.acting, about.born_as.as_deref()).into_iter().find_map(|(account, subject)| {
        let found = match (&about.login, &dir) {
            (Some(login), _) => view.holds_login(agent, login, &subject),
            (None, Some(dir)) => view.holds_dir(agent, dir, &subject),
            (None, None) => None,
        };
        found.map(|(_, pause)| Holding { account, event: matches!(pause.state.cause, Cause::Event { .. }) })
    })
}

/// Why `about` may not start a turn now, where a pause holds it.
pub(crate) fn refusal(node: &Node, about: &About) -> Option<String> {
    holding(node, about).map(|holding| said(holding.account.as_ref(), holding.event))
}

/// Why a conversation of `agent` in the login `home` (its default where
/// none is given), acting as `acting` and born as `born`, may not be made
/// now, where a pause holds it: asked before its host is asked to make a
/// thread or a fork.
pub(crate) fn born_refusal(
    node: &Node,
    acting: &Acting,
    agent: &AgentName,
    home: Option<&Path>,
    born: &[BornAs],
) -> Option<String> {
    let view = node.risk.view();
    if !view.any() {
        return None;
    }
    let dir = home.map(Path::to_path_buf).or_else(|| crate::usage::default_login(node, agent.as_str()))?;
    subjects(node, acting, Some(born)).into_iter().find_map(|(account, subject)| {
        view.holds_dir(agent, &dir, &subject)
            .map(|(_, pause)| said(account.as_ref(), matches!(pause.state.cause, Cause::Event { .. })))
    })
}

/// What a pause says, to the account it holds, or of the machine's own use:
/// one a holder set, or one an event of Claude's safety classifier set.
pub(crate) fn said(account: Option<&HubAccount>, event: bool) -> String {
    let whose = account.map_or_else(|| "this machine's own".to_string(), |account| format!("{}'s", account.account));
    if event {
        format!(
            "{whose} use of this login is paused, as Claude's safety classifier stopped a conversation working for it here; \
             what is for it waits until a holder of the machine lets the pause go"
        )
    } else {
        format!(
            "{whose} use of this login is paused by a holder of the machine; what is for it waits until the pause is let go"
        )
    }
}

/// What a pause of `subject` may have said, whoever set it.
pub(super) fn said_of(subject: &Subject) -> [String; 2] {
    let account = match subject {
        Subject::Here => None,
        Subject::Account { hub, account, .. } => Some(HubAccount { hub: hub.clone(), account: account.clone() }),
    };
    [said(account.as_ref(), false), said(account.as_ref(), true)]
}

/// The subjects `about` works for.
pub(crate) fn subjects_of(node: &Node, about: &About) -> Vec<Subject> {
    subjects(node, &about.acting, about.born_as.as_deref()).into_iter().map(|(_, subject)| subject).collect()
}

/// The subjects a conversation acting as `acting` works for, each with its
/// account: of an account, the account of its name it was born for, or, of
/// one born before that was kept, the account of its name as the hub's
/// directory has it now, held by a pause of any account of that name where
/// the directory has none.
fn subjects(node: &Node, acting: &Acting, born: Option<&[BornAs]>) -> Vec<(Option<HubAccount>, Subject)> {
    let Acting::Accounts { accounts } = acting else { return vec![(None, Subject::Here)] };
    accounts
        .iter()
        .map(|account| {
            let known =
                born.into_iter().flatten().find(|born| born.hub == account.hub && born.account == account.account);
            let opened = known.map(|born| born.generation).or_else(|| {
                node.link_of(&account.hub)
                    .and_then(|link| link.view().directory.account(&account.account).map(|it| it.opened))
            });
            let subject = Subject::Account { hub: account.hub.clone(), account: account.account.clone(), opened };
            (Some(account.clone()), subject)
        })
        .collect()
}
