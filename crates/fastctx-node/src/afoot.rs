//! What is afoot on this machine, told to each hub it is on whenever it may
//! have changed (`world-network.md`, 近况): its residents at the grain of
//! turns and the jobs running here, each with the accounts of that hub it
//! works for. A hub hears only of what works for its own accounts; the
//! link tells it only what changed since it last told it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use fastctx_net::link::Link;
use fastctx_types::ResidentId;
use fastctx_types::town::{Afoot, AfootJob, AfootResident, WhoReply};

use crate::Node;

/// How long after a change what is afoot is worked out again, gathering the
/// changes that come with it: a job's output changes it many times a second,
/// and turns start and end in bursts. Each time reads every resident here.
const SETTLE: Duration = Duration::from_secs(1);

/// Tells the hubs what is afoot here from now on, each time a resident or a
/// job changes, or a hub's view does, until the node stops.
pub(crate) fn start(node: &Arc<Node>) {
    let residents = node.residents.changes();
    let jobs = node.jobs.subscribe();
    let views = node.views.subscribe();
    let node = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let (node, mut residents, mut views, mut jobs) =
            (node.clone(), residents.clone(), views.clone(), jobs.resubscribe());
        async move {
            loop {
                {
                    let Some(node) = node.upgrade() else { return };
                    match crate::server::who_here(&node, true, None, None).await {
                        Ok(reply) => {
                            for link in node.links() {
                                link.tell_afoot(of(&node, &link, &reply));
                            }
                        }
                        Err(failure) => node.log.line(format_args!("reading what is afoot here: {failure}")),
                    }
                }
                tokio::select! {
                    changed = residents.changed() => if changed.is_err() { return },
                    changed = views.changed() => if changed.is_err() { return },
                    job = jobs.recv() => match job {
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    },
                }
                tokio::time::sleep(SETTLE).await;
                residents.borrow_and_update();
                views.borrow_and_update();
                loop {
                    match jobs.try_recv() {
                        Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::TryRecvError::Empty) => break,
                        Err(tokio::sync::broadcast::error::TryRecvError::Closed) => return,
                    }
                }
            }
        }
    });
}

/// What `link`'s hub hears of `reply`: the residents and jobs that work for
/// one of its accounts, with those accounts; a page's job, which whoever
/// may work here sees, for the account this machine is registered under
/// where it is logged in here, which works here whatever else does (a login
/// here that only lends its agents to others does not see it).
fn of(node: &Node, link: &Link, reply: &WhoReply) -> Afoot {
    let mut afoot = Afoot::default();
    let mut working: HashMap<ResidentId, Vec<fastctx_types::AccountName>> = HashMap::new();
    for resident in &reply.residents {
        let accounts = node.accounts_on(link, &resident.about.acting);
        working.insert(resident.about.id.clone(), accounts.clone());
        if !accounts.is_empty() {
            let mut row = resident.clone().at_turn_grain();
            if row.former_hosts.as_ref().is_some_and(|former| &former.hub != link.hub()) {
                row.former_hosts = None;
            }
            afoot.residents.insert(
                resident.about.id.clone(),
                AfootResident {
                    resident: row,
                    accounts,
                    shared_on: crate::record_ownership::origin(node, &resident.about),
                    // The hub seals the birth itself.
                    born_seal: None,
                },
            );
        }
    }
    let hub = &link.membership().id;
    for job in &reply.jobs {
        let accounts = match (&job.owner, &job.account) {
            // A page's, whatever account an earlier release wrote on it.
            (fastctx_types::run::JobOwner::Page { .. }, _) => {
                let view = link.view();
                let owner = view.me().and_then(|me| me.home.clone().filter(|home| me.logins.contains(home)));
                owner.into_iter().collect()
            }
            (_, Some(account)) if account.hub == *hub => vec![account.account.clone()],
            (_, Some(_)) => Vec::new(),
            (fastctx_types::run::JobOwner::Resident(owner), None) if node.is_me(&owner.machine) => {
                working.get(&owner.resident).cloned().unwrap_or_default()
            }
            (fastctx_types::run::JobOwner::Resident(_), None) => Vec::new(),
        };
        if !accounts.is_empty() {
            afoot.jobs.insert(job.job.clone(), AfootJob { job: job.clone(), accounts });
        }
    }
    afoot
}
