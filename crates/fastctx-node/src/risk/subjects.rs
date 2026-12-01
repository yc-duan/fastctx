//! Whose use of which login a conversation is, and whether a pause holds
//! it. Unlike an allowance, of which one account's is enough to let a
//! conversation working for several in, one paused subject holds it.

use crate::Node;
use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::residents::About;
use fastctx_types::risk::{PauseState, Subject};

/// The pause holding `about`'s turns on the login it is in, and the account
/// it holds, none where it holds the machine's own use.
pub(crate) fn holding(node: &Node, about: &About) -> Option<(Option<HubAccount>, PauseState)> {
    let view = node.risk.view();
    if !view.any() {
        return None;
    }
    let dir = crate::usage::login_dir(node, about)?;
    subjects(node, about).into_iter().find_map(|(account, subject)| {
        view.holds(&about.host.agent, &dir, &subject).map(|pause| (account, pause.state.clone()))
    })
}

/// Why `about` may not start a turn now, where a pause holds it.
pub(crate) fn refusal(node: &Node, about: &About) -> Option<String> {
    holding(node, about).map(|(account, _)| said(account.as_ref()))
}

/// What a pause says, to the account it holds, or of the machine's own use.
pub(crate) fn said(account: Option<&HubAccount>) -> String {
    let whose = account.map_or_else(|| "this machine's own".to_string(), |account| format!("{}'s", account.account));
    format!(
        "{whose} use of this login is paused by a holder of the machine; what is for it waits until the pause is let go"
    )
}

/// The subjects `about` works for, each with its account: of an account, the
/// account of its name it was born for, or as the hub's directory has it
/// now where it was born before that was kept.
fn subjects(node: &Node, about: &About) -> Vec<(Option<HubAccount>, Subject)> {
    let Acting::Accounts { accounts } = &about.acting else { return vec![(None, Subject::Here)] };
    accounts
        .iter()
        .map(|account| {
            let born =
                about.born_as.iter().flatten().find(|born| born.hub == account.hub && born.account == account.account);
            let opened = born.map(|born| born.generation).or_else(|| {
                node.link_of(&account.hub)
                    .and_then(|link| link.view().directory.account(&account.account).map(|it| it.opened))
            });
            let subject = Subject::Account { hub: account.hub.clone(), account: account.account.clone(), opened };
            (Some(account.clone()), subject)
        })
        .collect()
}
