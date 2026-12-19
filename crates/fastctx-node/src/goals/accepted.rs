//! Read the account outside the conversation gates. A local transition
//! during the read invalidates even a result that says there is no goal.
use super::{archive::Storage, operations, watching};
use crate::Node;
use crate::data::places::Using;
use fastctx_platform::doing::{Mutex, MutexGuard};
use fastctx_types::access::HubAccount;
use fastctx_types::goals::View;
use fastctx_types::ipc::Failure;
use fastctx_types::{Address, ResidentId};
use std::sync::Arc;

pub(super) type Record = (View, Storage);

/// Mutations compare the exact revision they read. A timer may no longer
/// have a live goal at all when it returns from an external action.
pub(super) enum Purpose<'a> {
    Change(&'a HubAccount),
    Timer,
}

async fn fetch(node: &Arc<Node>, address: &Address, purpose: &Purpose<'_>) -> Result<Option<Record>, Failure> {
    let id = &address.resident;
    let account = match purpose {
        Purpose::Change(account) => (*account).clone(),
        Purpose::Timer => {
            let account = node.goals.views.lock().get(id).map(|view| view.account.clone());
            let Some(account) = account else { return Ok(None) };
            account
        }
    };
    operations::by_id(node, id, &account).await.map(Some)
}

/// Return the gates even on read failure so a replay can still see a
/// settled operation and a superseded timer can be retired.
pub(super) async fn acquire<'a>(
    node: &Arc<Node>,
    gate: &'a Mutex<()>,
    address: &Address,
    purpose: Purpose<'_>,
) -> (MutexGuard<'a, ()>, Using, Result<Option<Record>, Failure>) {
    let id = &address.resident;
    let local = node.is_me(&address.machine);
    let room = if local { id.to_string() } else { address.key() };
    loop {
        let before = watching::applied(node, id);
        let availability = node.residents.availability(id);
        let answer =
            if local && node.residents.active(id).is_err() { Ok(None) } else { fetch(node, address, &purpose).await };
        let action = gate.lock().await;
        let place = node.places.using(&room).await;
        if local && node.residents.active(id).is_err() {
            return (action, place, Ok(None));
        }
        if availability != node.residents.availability(id) || before != watching::applied(node, id) {
            continue;
        }
        let answer = match answer {
            Ok(Some(record)) => operations::checked(node, address, record).await.map(Some),
            other => other,
        };
        return (action, place, answer);
    }
}

/// Reacquire the authoritative goal after any external work. An
/// account change invalidates the old view even if the local id matches.
pub(super) async fn for_timer<'a>(
    node: &Arc<Node>,
    gate: &'a Mutex<()>,
    id: &ResidentId,
) -> (MutexGuard<'a, ()>, Using, Result<Option<View>, Failure>) {
    let address = Address { machine: node.machine(), resident: id.clone() };
    let (action, place, result) = acquire(node, gate, &address, Purpose::Timer).await;
    (action, place, result.map(|record| record.map(|(view, _)| view)))
}
