//! Drives durable goal decisions without holding shared locks across outside work.

pub(crate) mod checkpoint;
pub(crate) mod compaction;
mod driver;
mod effects;
mod judging;
mod material_size;
mod material_store;
mod materials;
mod policy;
mod returned;
mod uptime;
mod waiting;
mod words;

use super::{intents, operations, state};
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::goals::{Author, Status, Updated, View};
use fastctx_types::ipc::Failure;
use fastctx_types::timers::{Action, Owner};
use fastctx_types::{NoticeId, ResidentId};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

pub(crate) use effects::fire;

pub(crate) struct Running {
    epoch: String,
    uptime: uptime::Uptime,
    inputs: Mutex<HashMap<ResidentId, u64>>,
    workers: Mutex<HashMap<ResidentId, bool>>,
    errors: Mutex<HashMap<ResidentId, String>>,
    checkpoints: Mutex<HashMap<ResidentId, checkpoint::Checkpoint>>,
}

impl Default for Running {
    fn default() -> Self {
        Self {
            epoch: crate::speech::new_id("goal-node").to_string(),
            uptime: Default::default(),
            inputs: Default::default(),
            workers: Default::default(),
            errors: Default::default(),
            checkpoints: Default::default(),
        }
    }
}

fn clock(node: &Node) -> policy::Clock {
    let reading = node.goals.engine.uptime.read();
    policy::Clock {
        now: jiff::Timestamp::now(),
        epoch: format!("{}:{}", node.goals.engine.epoch, reading.generation),
        online_ms: reading.online_ms,
    }
}

pub(crate) fn observe_view(node: &Node, id: &ResidentId, view: &View) {
    let mut inputs = node.goals.engine.inputs.lock();
    if view.goal.as_ref().is_some_and(|goal| goal.retired.is_none()) {
        inputs.entry(id.clone()).or_default();
    } else {
        inputs.remove(id);
    }
    drop(inputs);
    if view.goal.as_ref().is_none_or(|goal| !goal.active() || goal.runtime.retry.is_none()) {
        node.goals.engine.checkpoints.lock().remove(id);
    }
}

pub(crate) fn requests(node: &Node, resident: &ResidentId, work: &str) -> bool {
    if node.residents.active(resident).is_err() {
        return false;
    }
    node.goals.views.lock().get(resident).is_some_and(|view| {
        view.pending.is_none()
            && view.goal.as_ref().is_some_and(|goal| {
                goal.retired.is_none()
                    && goal.status != Status::Complete
                    && goal.runtime.pending.as_ref().is_some_and(|pending| pending.id.as_str() == work)
            })
    })
}

/// Called for actual input, a new turn, or completion of initial conversation setup.
/// Retry and status chatter do not count as work becoming ready.
pub(crate) fn input_changed(node: &Node, id: &ResidentId) {
    let changed = {
        let mut inputs = node.goals.engine.inputs.lock();
        if let Some(revision) = inputs.get_mut(id) {
            *revision = revision.wrapping_add(1);
            true
        } else {
            false
        }
    };
    if changed {
        node.goals.changed.send_modify(|revision| *revision = revision.wrapping_add(1));
    }
}

fn generation(node: &Node, id: &ResidentId) -> String {
    let revision = node.goals.engine.inputs.lock().get(id).copied().unwrap_or(0);
    let reading = node.goals.engine.uptime.read();
    format!("{}:{}:{revision}", node.goals.engine.epoch, reading.generation)
}

pub(crate) async fn timing(node: &Node, id: &ResidentId, view: &View) -> Result<(), Failure> {
    let table = crate::timers::table(node)?;
    let key = format!("goal:{id}");
    let owner = Owner::Goal { resident: id.clone() };
    let current = table.get(&key).await.map_err(failure)?;
    if current.as_ref().is_some_and(|timer| timer.owner != owner) {
        return Err(Failure::new("the goal's timer ID belongs to another owner"));
    }
    let pending = view
        .goal
        .as_ref()
        .filter(|goal| view.pending.is_none() && goal.retired.is_none() && goal.status != Status::Complete)
        .and_then(|goal| goal.runtime.pending.as_ref().map(|work| (goal, work)));
    if let Some((goal, work)) = pending {
        let action = Action::Goal { resident: id.clone(), goal: goal.id.clone(), work: work.id.clone() };
        if current
            .as_ref()
            .is_none_or(|timer| timer.delivery != work.id || timer.due != work.due || timer.action != action)
        {
            table.set(key, owner, work.due, action, work.id.clone()).await.map_err(failure)?;
            crate::timeline::described(node, id);
        }
    } else if current.is_some() {
        table.cancel(&key).await.map_err(failure)?;
        crate::timeline::described(node, id);
    }
    Ok(())
}

/// How long after some conversation changed the goals of those that did
/// not are driven again. A goal is driven at once when its own conversation
/// changes, when a goal does, and every half minute; driven again at every
/// change of any conversation on the machine, each goal read its inbox, its
/// controls and its composer many times a second for changes not its own.
const OTHERS_AFTER: Duration = Duration::from_secs(5);

pub(crate) fn start(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut changed = node.goals.changed.subscribe();
            let mut residents = node.residents.changes();
            let mut tick = tokio::time::interval(Duration::from_secs(30));
            // Where the residents' changes stood when last looked at, whether
            // every goal is driven this round, and when those of conversations
            // that did not change are driven next.
            let (mut seen, mut all) = (0u64, true);
            let mut others: Option<tokio::time::Instant> = None;
            loop {
                node.goals.engine.uptime.read();
                let moved = node.residents.changed_since(seen);
                seen = moved.at;
                let everyone = all || moved.everyone;
                let ids: Vec<_> = node
                    .goals
                    .views
                    .lock()
                    .iter()
                    .filter(|(id, view)| {
                        (everyone || moved.has(id))
                            && view.pending.is_none()
                            && view.goal.as_ref().is_some_and(|goal| {
                                goal.retired.is_none()
                                    && (goal.active() || goal.claim.is_some() || goal.runtime.pending.is_some())
                            })
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in ids {
                    schedule(&node, id);
                }
                if everyone {
                    others = None;
                } else if moved.any() && others.is_none() {
                    others = Some(tokio::time::Instant::now() + OTHERS_AFTER);
                }
                let rest = async {
                    match others {
                        Some(at) => tokio::time::sleep_until(at).await,
                        None => std::future::pending().await,
                    }
                };
                all = tokio::select! {
                    result = changed.changed() => { if result.is_err() { return; } true },
                    result = residents.changed() => { if result.is_err() { return; } false },
                    _ = tick.tick() => true,
                    () = rest => true,
                };
            }
        }
    });
}

fn schedule(node: &Arc<Node>, id: ResidentId) {
    {
        let mut workers = node.goals.engine.workers.lock();
        if let Some(dirty) = workers.get_mut(&id) {
            *dirty = true;
            return;
        }
        workers.insert(id.clone(), false);
    }
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, id) = (node.clone(), id.clone());
        async move {
            loop {
                let result = driver::reconcile(&node, &id).await;
                {
                    let mut errors = node.goals.engine.errors.lock();
                    match result {
                        Ok(()) => {
                            errors.remove(&id);
                        }
                        Err(error) => {
                            if errors.get(&id) != Some(&error.message) {
                                node.log.line(format_args!("driving {id}'s goal: {}", error.message));
                                errors.insert(id.clone(), error.message);
                            }
                        }
                    }
                }
                let mut workers = node.goals.engine.workers.lock();
                if workers.get_mut(&id).is_some_and(std::mem::take) {
                    continue;
                }
                workers.remove(&id);
                break;
            }
        }
    });
}

/// The action and place gates belong to the caller. Effects are installed only from accepted records.
async fn commit(node: &Arc<Node>, view: &View, mut decision: policy::Decision) -> Result<(), Failure> {
    if !crate::account_features::read(node, &view.account).await?.goals {
        return Ok(());
    }
    let operation = crate::speech::new_id("goal-decision").to_string();
    let at = jiff::Timestamp::now();
    let turn = decision.goal.runtime.settled_turn.clone();
    state::remember(
        &mut decision.goal,
        state::Change { operation: &operation, author: Author::World, turn, at },
        decision.kind,
        decision.reason,
    );
    let resident = decision.goal.resident.clone();
    let directory = node.world.owner(&node.names(), &resident);
    let mut intent = intents::Intent {
        access: None,
        operation: operation.clone(),
        input_hash: operation,
        resident: resident.clone(),
        account: view.account.clone(),
        expected: view.version,
        proposed: Some(decision.goal),
        at,
        phase: intents::Phase::Prepared,
    };
    intents::keep(node, &directory, &intent).await.map_err(failure)?;
    super::recovery::schedule(node, resident);
    match operations::finish(node, &mut intent).await? {
        Updated::Goal { .. } => Ok(()),
        Updated::History { .. } | Updated::Past { .. } => Err(Failure::new("a goal mutation returned history")),
        Updated::Conflict { .. } => {
            node.goals.changed.send_modify(|revision| *revision = revision.wrapping_add(1));
            Ok(())
        }
    }
}

fn new_work() -> NoticeId {
    crate::speech::new_id("goal-work")
}
fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}
