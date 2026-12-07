//! What a conversation working for an account that does not own this
//! computer reads of its networks (`Call::Accounts`): the networks that
//! account is on, and of each what is its own. The machines and accounts a
//! network has stay, as names to be resolved by, and the accounts this
//! conversation works for are given as the ones logged in, the ones it acts
//! as. What this computer's other accounts are logged in to, share, are
//! assisted with, own as projects, made as tokens or were told of goes.

use fastctx_types::access::Acting;
use fastctx_types::accounts::AccountsReply;

/// Narrows `reply` to the accounts `acting` works for.
pub(crate) fn narrow(reply: &mut AccountsReply, acting: &Acting) {
    let Acting::Accounts { accounts } = acting else { return };
    reply.hubs.retain_mut(|seen| {
        let ours: Vec<_> =
            accounts.iter().filter(|account| account.hub == seen.hub).map(|account| account.account.clone()).collect();
        if ours.is_empty() {
            return false;
        }
        seen.logins = ours.clone();
        seen.history.retain(|account| ours.contains(account));
        seen.synced.retain(|sync| ours.contains(&sync.account));
        seen.machine_notices.retain(|notice| ours.contains(&notice.account));
        seen.shares.retain(|share| ours.contains(&share.account));
        seen.assists.retain(|assist| ours.contains(&assist.account));
        seen.troubles.clear();
        seen.plans.clear();
        seen.acting.clear();
        seen.projects.clear();
        seen.arrivals.clear();
        seen.links.clear();
        seen.tokens.clear();
        true
    });
    // This computer's own history switch is its owner's.
    reply.history = false;
    reply.dissolved.clear();
}
