//! A lost release cannot leave the destination waiting indefinitely.
//! Only a worker waiting for a new command checks its conversation.
use crate::Node;
use fastctx_types::{MachineName, ResidentId, access::HubAccount};

pub(super) fn current(node: &Node, id: &ResidentId, scope: &HubAccount, from: &MachineName, key: &str) -> bool {
    let Some(g) = node.desktop.current(id) else { return false };
    if g.scope != *scope || g.machine != *from || g.id != key {
        return false;
    }
    let Ok((_, view)) = super::routing::owner(node, scope) else { return false };
    if !g.live(&view) || super::room(node, id, scope).is_err() {
        return false;
    }
    let Some((about, _)) = node.residents.about(id) else { return false };
    let (Some(thread), Ok(host)) = (about.session.as_deref(), node.codex.of(node, &about)) else { return false };
    host.running_turn(thread).as_deref() == Some(g.turn.as_str())
}

#[cfg(windows)]
pub(super) struct Watch {
    pub owner: std::sync::Weak<Node>,
    pub holder: super::station::Holder,
    pub key: String,
}

#[cfg(windows)]
impl Watch {
    async fn attached(&self) -> bool {
        use fastctx_types::{
            access::Purpose,
            desktop::{Answer, Control},
            remote::{RemoteCall, RemoteReply},
        };
        let Some(node) = self.owner.upgrade() else { return false };
        let h = &self.holder;
        if node.is_me(&h.origin) {
            return current(&node, &h.resident, &h.scope, &h.origin, &self.key);
        }
        let Ok((link, view)) = super::routing::owner(&node, &h.scope) else { return false };
        if super::Pair::live(&view, &h.scope, &h.origin).as_ref() != Some(&h.pair) {
            return false;
        }
        let request = Control::InUse { ticket: self.key.clone() };
        let call = RemoteCall::Desktop { resident: h.resident.clone(), request };
        matches!(link.call(&h.origin,&h.scope.account,Purpose::Agents,call).await,
            Ok(Ok(RemoteReply::Desktop(reply))) if *reply==Answer::InUse)
    }

    pub async fn detached(&self) {
        use std::time::Duration;
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if !matches!(tokio::time::timeout(Duration::from_secs(8), self.attached()).await, Ok(true)) {
                return;
            }
        }
    }
}
