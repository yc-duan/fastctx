//! Wait for idle operations and release only the selected workbench.
use super::*;

use crate::Node;
use std::sync::atomic::Ordering;

pub(super) async fn drain(node: &Arc<Node>, link: &Arc<Link>, run: &mut Run) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        let check = node.clone();
        match blocking(move || control::idle(&check)).await {
            Ok(()) => break,
            Err(e) if Instant::now() >= deadline => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
    if run.spec.is_source(&run.local)? {
        // Stop only idle runtimes belonging to this selected login. A
        // caller's working shell or another login is not ours to stop.
        let p = profiles::snapshot(&run.local.places, &run.spec.login.agent, &run.spec.login.home)?;
        let owner = fastctx_types::access::HubAccount { hub: run.spec.hub.clone(), account: run.spec.owner.clone() };
        let members: Vec<_> = node
            .residents
            .everyone()
            .filter(|r| {
                r.about.host.agent == p.agent
                    && r.about.home.as_deref().map_or(p.default, |h| crate::homes::same_dir(h, &p.dir))
            })
            .map(|r| (r.id, r.about.acting))
            .collect();
        for (id, acting) in members {
            // Complete early registrations which predate assignment of a
            // host session. Never request fresh authority for an absent guest.
            let scope = if node.serves(&acting, &owner.hub, &owner.account) {
                &owner
            } else if let fastctx_types::access::Acting::Accounts { accounts } = &acting
                && let [guest] = accounts.as_slice()
                && guest.hub == owner.hub
                && link.view().may_act_for(&guest.account, &run.spec.source.name)
            {
                guest
            } else {
                continue;
            };
            crate::record_ownership::register_at(node, &id, &acting, scope)
                .await
                .map_err(|e| anyhow::Error::msg(e.message))?;
        }
        let rooms: Vec<_> = node
            .residents
            .everyone()
            .filter(|r| {
                r.about.world_managed()
                    && r.about.host.agent == p.agent
                    && r.about.home.as_deref().map_or(p.default, |h| crate::homes::same_dir(h, &p.dir))
                    && node.residents.host_open(&r.id)
            })
            .map(|r| r.id)
            .collect();
        for id in rooms {
            ensure!(
                node.residents
                    .now(&id)
                    .is_none_or(|now| now.turn.is_none() && now.activity != fastctx_types::residents::Activity::Busy),
                "a conversation started another turn"
            );
            crate::lifecycle::release(node, &id, crate::lifecycle::ReleaseReason::Sleep)
                .await
                .map_err(|e| anyhow::Error::msg(e.message))?;
        }
        if p.agent.as_str() == "claude" {
            crate::claude::management::rest_login(node, &p.dir).await.map_err(|e| anyhow::Error::msg(e.message))?;
        }
    }
    link.checkpoint_view().await.map_err(anyhow::Error::msg)?;
    run.spec.check(&link.view())?;
    let check = node.clone();
    blocking(move || control::idle(&check)).await?;
    let stage = if run.spec.is_source(&run.local)? { Stage::Preparing } else { Stage::Installing };
    run.update(stage, run.status.detail.clone())?;
    node.logins.restart_for_login.store(true, Ordering::Release);
    crate::handoff::hand_over(node.clone());
    Ok(())
}
