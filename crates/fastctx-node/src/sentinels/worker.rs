//! Account watches dispatch bounded work; sleeping sentinels have no resident task.
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_sentinel::{lifecycle, ports::Fired, resident::Host};
use fastctx_types::{
    SentinelId,
    access::{Acting, HubAccount},
};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::Semaphore;

pub(super) struct Worker {
    pub engine: OnceLock<Arc<Host>>,
    slots: Arc<Semaphore>,
    /// The sentinels being worked on, each with what it was told meanwhile.
    active: Mutex<HashMap<(HubAccount, SentinelId), Again>>,
    errors: Mutex<HashMap<String, String>>,
}
impl Default for Worker {
    fn default() -> Self {
        Self {
            engine: OnceLock::new(),
            slots: Arc::new(Semaphore::new(8)),
            active: Mutex::new(HashMap::new()),
            errors: Mutex::new(HashMap::new()),
        }
    }
}

/// What a sentinel was told while it was worked on, taken up once that
/// work ends: a change of its records or its account's settings, read anew;
/// timers that fired, each fired in turn. None of it is lost to work
/// already under way, which may have read its records before the change.
#[derive(Default)]
struct Again {
    reconcile: bool,
    fired: std::collections::VecDeque<Fired>,
}

impl Again {
    fn tell(&mut self, fired: Option<Fired>) {
        match fired {
            Some(fired) => self.fired.push_back(fired),
            None => self.reconcile = true,
        }
    }

    /// What is to be done next, if anything: a timer fired, or a reading anew.
    fn next(&mut self) -> Option<Option<Fired>> {
        match self.fired.pop_front() {
            Some(fired) => Some(Some(fired)),
            None => std::mem::take(&mut self.reconcile).then_some(None),
        }
    }
}
pub(super) fn engine(node: &Arc<Node>) -> Result<Arc<Host>, String> {
    if let Some(host) = node.sentinels.worker.engine.get() {
        return Ok(host.clone());
    }
    let records = node.sentinels.records.get().ok_or("sentinel account record service is not connected")?.clone();
    let timers = node.sentinels.timers.get().ok_or("sentinel durable timer service is not connected")?.clone();
    Ok(node
        .sentinels
        .worker
        .engine
        .get_or_init(|| {
            Arc::new(Host::new(
                node.world.path().join("sentinels"),
                records,
                timers,
                Arc::new(super::effects::Effects(Arc::downgrade(node))),
            ))
        })
        .clone())
}
/// The longest the discovery of accounts to watch sleeps with nothing told:
/// new ways, and every change of the sentinels here (the SENTINELS topic,
/// which a registration made here moves too), wake it first.
const DISCOVERY_QUIET: Duration = Duration::from_secs(10 * 60);
/// The longest an account's watch goes without listing its sentinels anew:
/// a safety net under the watch, which tells every change.
const LIST_QUIET: Duration = Duration::from_secs(30 * 60);

pub(crate) fn start(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut watchers = HashMap::new();
            let mut timers_started = false;
            let mut ways = node.ways.subscribe();
            let mut moved = node.topics.watch();
            loop {
                let sentinels = node.topics.revision(fastctx_types::topics::SENTINELS);
                if let Ok(host) = engine(&node) {
                    if !timers_started {
                        start_timers(&node);
                        timers_started = true;
                    }
                    let mut scopes = BTreeSet::new();
                    for link in node.links() {
                        for account in node.accounts_on(&link, &Acting::Here) {
                            scopes.insert(HubAccount { hub: link.membership().id.clone(), account });
                        }
                    }
                    for resident in node.residents.everyone() {
                        if let Acting::Accounts { accounts } = resident.about.acting {
                            scopes.extend(accounts);
                        }
                    }
                    match host.known() {
                        Ok(known) => {
                            for registration in known {
                                scopes.insert(registration.scope);
                            }
                        }
                        Err(error) => report(&node, "discovery", Some(error)),
                    }
                    for scope in scopes {
                        if watchers.get(&scope).is_none_or(|task: &tokio::task::JoinHandle<()>| task.is_finished()) {
                            let (node, scope_copy) = (node.clone(), scope.clone());
                            watchers.insert(
                                scope,
                                fastctx_platform::lasting::spawn(move || watch_scope(node.clone(), scope_copy.clone())),
                            );
                        }
                    }
                }
                let quiet = tokio::time::sleep(DISCOVERY_QUIET);
                tokio::pin!(quiet);
                loop {
                    tokio::select! {
                        changed = ways.changed() => { if changed.is_err() { return } break }
                        changed = moved.changed() => {
                            if changed.is_err() { return }
                            if node.topics.revision(fastctx_types::topics::SENTINELS) != sentinels { break }
                        }
                        () = &mut quiet => break,
                    }
                }
            }
        }
    });
}
async fn watch_scope(node: Arc<Node>, scope: HubAccount) {
    let key = format!("account {:?}", scope);
    let mut retry = crate::again::Again::default();
    loop {
        let result: Result<(), String> = async {
            let host = engine(&node)?;
            let records = &host.records;
            let mut changes = tokio::time::timeout(Duration::from_secs(60), records.watch(&scope, lifecycle::KIND))
                .await
                .map_err(|_| "subscribing to sentinel records timed out")?
                .map_err(|e| e.to_string())?;
            let mut settings =
                tokio::time::timeout(Duration::from_secs(60), records.watch(&scope, fastctx_sentinel::settings::KIND))
                    .await
                    .map_err(|_| "subscribing to sentinel settings timed out")?
                    .map_err(|e| e.to_string())?;
            let mut ways = node.ways.subscribe();
            // Listed whole as the watch begins, when it lagged, when the ways
            // change, and as a safety net at most `LIST_QUIET` after the last
            // listing, however much the watch tells meanwhile; between those
            // each change the watch tells is taken up alone, without listing
            // every one.
            let mut listed = BTreeSet::new();
            let mut relist = true;
            let mut relist_at = tokio::time::Instant::now() + LIST_QUIET;
            loop {
                if relist {
                    relist_at = tokio::time::Instant::now() + LIST_QUIET;
                    let heads = tokio::time::timeout(Duration::from_secs(60), records.list(&scope, lifecycle::KIND))
                        .await
                        .map_err(|_| "listing sentinel assignments timed out")?
                        .map_err(|e| e.to_string())?;
                    listed.clear();
                    for head in heads {
                        listed.insert(head.key.parse::<SentinelId>().map_err(|e| e.to_string())?);
                    }
                    let mut ids = listed.clone();
                    for registration in host.known()? {
                        if registration.scope == scope {
                            ids.insert(registration.definition.id);
                        }
                    }
                    for id in ids {
                        enqueue(&node, scope.clone(), id, None).await;
                    }
                    report(&node, &key, None);
                    super::keys::forget_if_moved(&node, &scope).await;
                    relist = false;
                }
                use tokio::sync::broadcast::error::RecvError;
                tokio::select! {
                    changed = changes.recv() => match changed {
                        Ok(change) => {
                            if let Ok(id) = change.key.parse::<SentinelId>() {
                                if change.version.is_some() {
                                    listed.insert(id.clone());
                                } else {
                                    listed.remove(&id);
                                }
                                enqueue(&node, scope.clone(), id, None).await;
                            }
                        }
                        Err(RecvError::Lagged(_)) => relist = true,
                        Err(error) => return Err(error.to_string()),
                    },
                    changed = settings.recv() => match changed {
                        // The account's settings bear on each of its sentinels.
                        Ok(_) => {
                            let mut ids = listed.clone();
                            for registration in host.known()? {
                                if registration.scope == scope {
                                    ids.insert(registration.definition.id);
                                }
                            }
                            for id in ids {
                                enqueue(&node, scope.clone(), id, None).await;
                            }
                        }
                        Err(RecvError::Lagged(_)) => relist = true,
                        Err(error) => return Err(error.to_string()),
                    },
                    changed = ways.changed() => {
                        changed.map_err(|e| e.to_string())?;
                        relist = true;
                    }
                    () = tokio::time::sleep_until(relist_at) => relist = true,
                }
            }
        }
        .await;
        if let Err(error) = result {
            report(&node, &key, Some(error));
        }
        tokio::time::sleep(retry.next()).await;
    }
}
fn start_timers(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let timers = node.sentinels.timers.get().expect("engine has timer service");
            let mut retry = crate::again::Again::default();
            loop {
                let subscribed = tokio::time::timeout(Duration::from_secs(60), timers.subscribe()).await;
                let result = match subscribed {
                    Ok(Ok(mut events)) => {
                        retry.reset();
                        loop {
                            match events.recv().await {
                                Ok(fired) => {
                                    use fastctx_sentinel::ports::TimerAction;
                                    let (scope, id) = match &fired.timer.action {
                                        TimerAction::RunReflex { scope, id, .. }
                                        | TimerAction::WakeSentinel { scope, id, .. } => (scope.clone(), id.clone()),
                                    };
                                    enqueue(&node, scope, id, Some(fired)).await;
                                }
                                Err(error) => break error.to_string(),
                            }
                        }
                    }
                    Ok(Err(error)) => error,
                    Err(_) => "subscribing to sentinel timers timed out".into(),
                };
                report(&node, "timers", Some(result));
                tokio::time::sleep(retry.next()).await;
            }
        }
    });
}
/// Works on the sentinel `id` of `scope`, for the timer `fired` or to read
/// it anew, in one of the worker's slots; one being worked on already is
/// told, to take it up once that work ends (`Again`).
async fn enqueue(node: &Arc<Node>, scope: HubAccount, id: SentinelId, fired: Option<Fired>) {
    let key = (scope.clone(), id.clone());
    let told = |fired: Option<Fired>| {
        let mut active = node.sentinels.worker.active.lock();
        match active.get_mut(&key) {
            Some(again) => {
                again.tell(fired);
                None
            }
            None => Some(fired),
        }
    };
    let Some(fired) = told(fired) else { return };
    let Ok(slot) = node.sentinels.worker.slots.clone().acquire_owned().await else {
        return;
    };
    // Begun meanwhile by another telling: told to it.
    let fired = {
        let mut active = node.sentinels.worker.active.lock();
        match active.entry(key.clone()) {
            std::collections::hash_map::Entry::Occupied(mut begun) => {
                begun.get_mut().tell(fired);
                return;
            }
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert(Again::default());
                fired
            }
        }
    };
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let _slot = &slot;
        let (fired, node, scope, id, key) = (fired.clone(), node.clone(), scope.clone(), id.clone(), key.clone());
        async move {
            let mut fired = fired;
            loop {
                let result = work(&node, &scope, &id, fired).await;
                report(&node, &format!("{} {:?}", id, scope), result.err());
                let next = {
                    let mut active = node.sentinels.worker.active.lock();
                    let next = active.get_mut(&key).and_then(Again::next);
                    if next.is_none() {
                        active.remove(&key);
                    }
                    next
                };
                match next {
                    Some(next) => fired = next,
                    None => break,
                }
            }
        }
    });
}

/// One piece of work on a sentinel: the timer `fired`, or reading it anew.
async fn work(node: &Arc<Node>, scope: &HubAccount, id: &SentinelId, fired: Option<Fired>) -> Result<(), String> {
    let host = engine(node)?;
    delete_if_owner_deleted(node, &host, scope, id).await?;
    let registration = lifecycle::get(host.records.as_ref(), scope, id).await.map_err(|e| e.to_string())?;
    let goal = registration.as_ref().is_some_and(|(_, r)| r.definition.kind == fastctx_types::sentinel::Kind::Goal);
    if !crate::account_features::sentinel(node, scope, goal).await.map_err(|e| e.message)? {
        return Ok(());
    }
    if let Some(fired) = fired {
        host.fire(&fired).await?;
        tokio::time::timeout(
            Duration::from_secs(60),
            node.sentinels.timers.get().expect("engine has timers").acknowledge(&fired),
        )
        .await
        .map_err(|_| "acknowledging sentinel timer timed out")??;
    } else {
        host.reconcile(scope, id).await?;
    }
    if crate::account_features::sentinel(node, scope, goal).await.map_err(|e| e.message)? {
        super::delivery::pending(node, &host, scope, id).await?;
    }
    Ok(())
}
async fn delete_if_owner_deleted(node: &Node, host: &Host, scope: &HubAccount, id: &SentinelId) -> Result<(), String> {
    let Some((version, registration)) =
        lifecycle::get(host.records.as_ref(), scope, id).await.map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let owner = &registration.definition.owner;
    if !node.is_me(&owner.machine) {
        return Ok(());
    }
    let deleted: Option<Vec<fastctx_types::Address>> = fastctx_agent::state::load(
        &node.world.path().join("sentinel-deleted-owners").join(format!("{}.json", owner.resident)),
    )?;
    if deleted.is_some_and(|owners| owners.contains(owner)) {
        tokio::time::timeout(
            Duration::from_secs(60),
            host.records.compare_exchange(scope, lifecycle::KIND, id.as_str(), Some(version), None),
        )
        .await
        .map_err(|_| "deleting an orphan sentinel timed out")?
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub(crate) fn report(node: &Node, key: &str, error: Option<String>) {
    let changed = {
        let mut errors = node.sentinels.worker.errors.lock();
        match error {
            Some(error) if errors.get(key) != Some(&error) => {
                errors.insert(key.into(), error.clone());
                Some(error)
            }
            None => {
                errors.remove(key);
                None
            }
            _ => None,
        }
    };
    if let Some(error) = changed {
        node.log.line(format_args!("sentinel {key}: {error}"));
    }
}
