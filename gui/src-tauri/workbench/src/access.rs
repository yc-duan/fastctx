//! Keep authorized editor documents under observation even when both
//! webviews have closed. Only the identity boundary leaves this process.
use crate::pipe::Output;
use fastctx_client::World;
use fastctx_types::{AccountName, MachineName, access::HubId, accounts::AccountsReply};
use std::collections::BTreeSet;

type Member = (HubId, MachineName, String, jiff::Timestamp, Option<AccountName>);

struct Audience {
    authority: Vec<u8>,
    members: BTreeSet<Member>,
}

// Traffic, presence, quotas and last-seen timestamps do not change the
// audience. Avoid discarding a document when another computer goes idle.
fn audience(now: &AccountsReply) -> Result<Audience, String> {
    let mut hubs = Vec::new();
    let mut members = BTreeSet::new();
    for hub in &now.hubs {
        let logins = hub.accounts.iter().filter(|user| hub.logins.contains(&user.name)).collect::<Vec<_>>();
        for m in &hub.members {
            members.insert((hub.hub.clone(), m.name.clone(), m.key.clone(), m.added, m.home.clone()));
        }
        let assists = hub
            .assists
            .iter()
            .map(|a| (&a.machine, &a.account, &a.agent, &a.home, a.until, &a.grants))
            .collect::<Vec<_>>();
        hubs.push((
            &hub.hub,
            &hub.here_key,
            &hub.logins,
            &hub.home,
            &hub.assets_sealed,
            logins,
            &hub.shares,
            assists,
            &hub.acting,
        ));
    }
    let authority = serde_json::to_vec(&(&now.machine, hubs)).map_err(|e| e.to_string())?;
    Ok(Audience { authority, members })
}

async fn follow(world: World, out: &Output, epoch: u64) -> Result<(), String> {
    let mut watch = world.watch_world().await.map_err(|e| e.to_string())?;
    let first = watch.next_accounts().await.map_err(|e| e.to_string())?;
    let mut previous = audience(&first)?;
    out.post(epoch, 0, "access", &first.machine)?;
    drop(first);
    loop {
        let now = watch.next_accounts().await.map_err(|e| e.to_string())?;
        let current = audience(&now)?;
        // New members do not invalidate existing files. Remember them too:
        // a document opened later may come from any of these computers.
        if previous.authority != current.authority || !previous.members.is_subset(&current.members) {
            return Ok(());
        }
        previous = current;
    }
}

pub(super) async fn protect(world: World, out: Output, epoch: u64) {
    let _ = follow(world, &out, epoch).await;
    let _ = out.post(epoch, 0, "locked", ());
}

pub(super) fn document_command(name: &str) -> bool {
    matches!(
        name,
        "read_binary" | "attachment_document" | "cancel_read" | "fetch_file" | "fetch_attachment" | "save_as"
    )
}
