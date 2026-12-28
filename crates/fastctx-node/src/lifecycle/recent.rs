//! A short follow-up can reuse an already subscribed thread. Idle Codex
//! retains the thread after unsubscribe; reattaching can restart its MCP
//! servers. This delay never applies to sleep, revocation or reclamation.

use crate::Node;
use fastctx_types::{residents::About, session::TurnHow};
use std::time::Duration;

const LINGER: Duration = Duration::from_secs(12);
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// False if another turn took over while the idle check was waiting.
/// No conversation or control lock is held across the delay.
pub(super) async fn elapsed(node: &Node, about: &About) -> bool {
    let Some(now) = node.residents.now(&about.id) else { return true };
    let Some(end) = now.last_end.as_deref() else { return true };
    if !about.world_started
        || end.how != TurnHow::Completed
        || end.compacted
        || !crate::assists::own_accounts(node, &about.acting)
        || crate::assists::assisting(node, &about.acting)
    {
        return true;
    }
    let age = jiff::Timestamp::now().as_millisecond().saturating_sub(end.at.as_millisecond());
    if age < 0 || age >= LINGER.as_millis() as i64 {
        return true;
    }
    let Ok(_slot) = SLOTS.try_acquire() else { return true };
    let Some(thread) = &about.session else { return true };
    if !node.codex.of(node, about).is_ok_and(|host| host.ready_for_followup(thread))
        || crate::memory_room::available().is_none_or(|bytes| bytes < crate::memory_room::HIGH + (512 << 20))
    {
        return true;
    }
    fastctx_platform::readings::counter("codex.followup.offered").add(1);
    tokio::time::sleep(LINGER.saturating_sub(Duration::from_millis(age as u64))).await;
    node.residents.now(&about.id).is_none_or(|later| later.last_turn == now.last_turn && later.since == now.since)
}
