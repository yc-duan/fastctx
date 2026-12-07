//! Account opt-ins are read from the existing versioned sentinel settings record.
//!
//! What an account opted into is kept a while once read, until told it
//! changed (`changed`): a goal looked at every few seconds asks its hub only
//! now and then, and what reads it holding a conversation's gates finds it
//! here rather than waiting for the hub.
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::{ResidentId, access::HubAccount, ipc::Failure, sentinel_settings::Settings};
use std::collections::HashMap;
use std::sync::{
    Arc, LazyLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

/// How long what was read is kept, should a change not be told.
const KEPT: Duration = Duration::from_secs(30);
/// How many accounts' are kept at most: past it, those read longest ago go.
const ACCOUNTS: usize = 1024;

static READ: LazyLock<Mutex<HashMap<HubAccount, (Instant, Settings)>>> = LazyLock::new(Default::default);
/// Changes told so far: a read begun before one is not kept.
static CHANGES: AtomicU64 = AtomicU64::new(0);

pub(crate) async fn read(node: &Node, account: &HubAccount) -> Result<Settings, Failure> {
    let keeps = !node.earlier.settings_read_earlier();
    if keeps
        && let Some((at, settings)) = READ.lock().get(account)
        && at.elapsed() < KEPT
    {
        return Ok(settings.clone());
    }
    let changes = CHANGES.load(Ordering::Acquire);
    // These settings belong to the account, rather than to a shared conversation.
    let settings = crate::record_access::within(None, async {
        fastctx_sentinel::settings::read(node.sentinels.records()?, account)
            .await
            .map(|(_, settings)| settings)
            .map_err(|error| Failure::not_run(error.to_string()))
    })
    .await?;
    if keeps {
        let mut read = READ.lock();
        if CHANGES.load(Ordering::Acquire) == changes {
            if read.len() >= ACCOUNTS {
                read.retain(|_, (at, _)| at.elapsed() < KEPT);
            }
            if read.len() < ACCOUNTS {
                read.insert(account.clone(), (Instant::now(), settings.clone()));
            }
        }
    }
    Ok(settings)
}

/// How long a session's listing of its tools waits for what its account
/// opted into, read from its hub, alongside the machines' scratch
/// directories and as long (`scratch`): past it the listing goes on as if
/// the account had opted into nothing.
pub(crate) const LISTED_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

pub(crate) async fn conversation(node: &Arc<Node>, resident: &ResidentId) -> Settings {
    let Some((about, _)) = node.residents.about(resident) else { return Settings::default() };
    let Ok(Some(account)) = crate::plan::load_account(node, resident, &about.acting).await else {
        return Settings::default();
    };
    read(node, &account).await.unwrap_or_default()
}

pub(crate) async fn require_goals(node: &Node, account: &HubAccount) -> Result<(), Failure> {
    if read(node, account).await?.goals { Ok(()) } else { Err(Failure::not_run(fastctx_types::goals::words::DISABLED)) }
}

pub(crate) async fn sentinel(node: &Node, account: &HubAccount, goal: bool) -> Result<bool, Failure> {
    let settings = read(node, account).await?;
    Ok(if goal { settings.goals } else { settings.sentinels })
}

pub(crate) fn changed(node: &Arc<Node>, account: HubAccount) {
    CHANGES.fetch_add(1, Ordering::AcqRel);
    READ.lock().remove(&account);
    node.tools_changed(None);
    crate::context::invalidations::hub(node, &account.hub);
    node.goals.changed.send_modify(|revision| *revision = revision.wrapping_add(1));
    let node = node.clone();
    fastctx_platform::task::spawn(async move {
        // Read again before any conversation's gates are taken: what reads it
        // under them finds it kept here rather than waiting for the hub.
        let _ = read(&node, &account).await;
        let views: Vec<_> = node
            .goals
            .views
            .lock()
            .iter()
            .filter(|(_, view)| view.account == account)
            .map(|(id, view)| (id.clone(), view.clone()))
            .collect();
        for (id, view) in views {
            let gate = crate::control_queue::gate(&node, &id);
            let _action = gate.lock().await;
            let _place = node.places.using(id.as_str()).await;
            if let Err(error) = crate::goals::operations::apply(&node, &id, &view).await {
                node.log.line(format_args!("updating {id}'s goal settings: {}", error.message));
            }
        }
    });
}
