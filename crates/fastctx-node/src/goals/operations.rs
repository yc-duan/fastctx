//! Serialize a local decision, compare it at the account, then apply the authoritative context.

use super::{
    accepted::{self, Record},
    intents::{self, Intent, Phase},
    records::Exchanged,
    state, words,
};
use crate::Node;
use fastctx_types::access::HubAccount;
use fastctx_types::goals::{Author, Goal, Owner, Request, Updated, UserChange, View};
use fastctx_types::ipc::Failure;
use fastctx_types::{Address, ResidentId};
use jiff::Timestamp;
use std::sync::Arc;
use std::time::Duration;

pub(crate) const KIND: &str = "goal";

pub(crate) async fn read(node: &Arc<Node>, resident: &Address, account: &HubAccount) -> Result<View, Failure> {
    loaded(node, resident, account).await.map(|(view, _)| view)
}

async fn loaded(
    node: &Arc<Node>,
    resident: &Address,
    account: &HubAccount,
) -> Result<(View, super::archive::Storage), Failure> {
    let record = by_id(node, &resident.resident, account).await?;
    checked(node, resident, record).await
}

/// Check the address and overlay any local stop at the time of use.
pub(super) async fn checked(
    node: &Arc<Node>,
    resident: &Address,
    (mut view, storage): Record,
) -> Result<Record, Failure> {
    if view.goal.as_ref().is_some_and(|goal| !super::same(node, &goal.resident, resident)) {
        return Err(Failure::new(words::CONVERSATION_CHANGED));
    }
    if node.is_me(&resident.machine) {
        let hold = super::lifecycle::hold(node, &resident.resident).await.map_err(failure)?;
        view.pending = super::lifecycle::pending(node, &resident.resident, &view, hold.as_ref());
    }
    Ok((view, storage))
}

/// Looks up a goal in an already authorized account, including its authoritative home.
pub(crate) async fn by_id(
    node: &Arc<Node>,
    resident: &ResidentId,
    account: &HubAccount,
) -> Result<(View, super::archive::Storage), Failure> {
    let record = bounded(node.goals.records.read(account, KIND, resident.as_str())).await?;
    let version = record.as_ref().map(|record| record.version);
    let (goal, storage): (Option<Goal>, _) = match record.and_then(|record| record.body) {
        Some(body) => {
            let (body, storage) = super::archive::decode(node, account, body).await?;
            (Some(serde_json::from_value(body).map_err(failure)?), storage)
        }
        None => (None, Default::default()),
    };
    if let Some(goal) = &goal {
        if goal.account != *account {
            return Err(Failure::new(words::ACCOUNT_CHANGED));
        }
        if goal.resident.resident != *resident {
            return Err(Failure::new(words::CONVERSATION_CHANGED));
        }
    }
    Ok((View { account: account.clone(), version, goal, pending: None }, storage))
}

#[derive(Default)]
pub(super) struct Origin {
    pub turn: Option<String>,
    pub issued: Option<super::submission::Issued>,
}

pub(super) async fn call(
    node: &Arc<Node>,
    resident: Address,
    account: HubAccount,
    author: Author,
    origin: Origin,
    request: Request,
) -> Result<Updated, Failure> {
    if matches!(request, Request::Read) {
        return read(node, &resident, &account).await.map(|view| Updated::Goal { view: Box::new(view) });
    }
    if matches!(request, Request::Past) {
        // The current goal is never among the earlier ones, even when kept
        // there just before a change that did not land.
        let view = read(node, &resident, &account).await?;
        let mut past = super::past::read(node, &resident, &account).await?;
        if let Some(goal) = &view.goal {
            past.goals.retain(|kept| kept.id != goal.id);
        }
        return Ok(Updated::Past { past });
    }
    if let Request::History { page } = &request {
        let view = read(node, &resident, &account).await?;
        let history = match view.goal {
            Some(goal) => super::archive::history(node, &goal, page.as_deref()).await?,
            None if page.is_none() => None,
            None => return Err(Failure::new("the goal whose history was requested no longer exists")),
        };
        return Ok(Updated::History { page: history.map(Box::new) });
    }
    let gate = crate::control_queue::gate(node, &resident.resident);
    let (_action, _place, initial) =
        accepted::acquire(node, &gate, &resident, accepted::Purpose::Change(&account)).await;
    let initial = initial.and_then(|record| record.ok_or_else(|| Failure::not_run(words::CONVERSATION_CHANGED)));
    change(node, resident, account, author, origin, request, initial).await
}

/// `call` for a caller that already holds the conversation's action gate and
/// keeps it from being deleted meanwhile, such as a handover holding its
/// management gate while it reopens a blocked colleague's goal. It takes
/// neither gate again.
pub(crate) async fn call_held(
    node: &Arc<Node>,
    resident: Address,
    account: HubAccount,
    author: Author,
    turn: Option<String>,
    request: Request,
) -> Result<Updated, Failure> {
    let initial = loaded(node, &resident, &account).await;
    change(node, resident, account, author, Origin { turn, issued: None }, request, initial).await
}

async fn change(
    node: &Arc<Node>,
    resident: Address,
    account: HubAccount,
    mut author: Author,
    origin: Origin,
    mut request: Request,
    initial: Result<Record, Failure>,
) -> Result<Updated, Failure> {
    if node.is_me(&resident.machine) {
        node.residents.active(&resident.resident)?;
        // A goal is worked at by turns the World starts: only a conversation
        // it holds has one (`world-layers.md`).
        if matches!(&request, Request::Change { change: UserChange::Open { .. } | UserChange::Resume, .. })
            && node.residents.about(&resident.resident).is_some_and(|(about, _)| !about.world_managed())
        {
            return Err(Failure::refused(words::NATIVE_CODEX));
        }
    }
    let directory = node.world.owner(&node.names(), &resident);
    if super::scope::pinned_at(&directory).await?.is_some_and(|pinned| pinned != account) {
        return Err(Failure::not_run(words::ACCOUNT_CHANGED));
    }
    let operation = match &request {
        Request::Change { operation, .. } | Request::Mark { operation, .. } => operation.clone(),
        Request::Read | Request::History { .. } | Request::Past => unreachable!(),
    };
    if operation.is_empty() {
        return Err(Failure::not_run(fastctx_types::goals::words::NO_OPERATION));
    }
    let existing = intents::read(&directory, &operation).await.map_err(failure)?;
    // A resident's command does not name a version. Replays use the same
    // precondition and input hash as the original attempt.
    if matches!(author, Author::Resident { .. })
        && let Request::Change { expected, .. } = &mut request
    {
        *expected = match &existing {
            Some(intent) => intent.expected,
            None => initial.as_ref().map_err(Clone::clone)?.0.version,
        };
    }
    let input_hash = fastctx_hands::files::content_hash(
        &serde_json::to_vec(&(&request, &author, crate::record_access::current())).map_err(failure)?,
    );
    if let Some(mut intent) = existing {
        if intent.input_hash != input_hash {
            return Err(Failure::not_run(fastctx_types::goals::words::REUSED_OPERATION));
        }
        return finish(node, &mut intent).await;
    }
    // Taken up only once a pause of its login's use is let go: taken up
    // before, it would be paused again at once (`lifecycle`). One asked and
    // done before is answered as it was, above.
    if node.is_me(&resident.machine)
        && matches!(&request, Request::Change { change: UserChange::Open { .. } | UserChange::Resume, .. })
        && node
            .residents
            .about(&resident.resident)
            .is_some_and(|(about, _)| crate::risk::refusal(node, &about).is_some())
    {
        return Err(Failure::not_run(words::USE_PAUSED));
    }
    let (current, storage) = initial?;
    let Origin { turn, issued } = origin;
    // A receipt above wins even when its original turn has ended. New
    // effects, however, still belong to the initiating turn and goal.
    if matches!(&author, Author::Resident{address} if super::same(node,address,&resident)) {
        authorize_current(node, &resident.resident, &current, turn.as_deref(), issued.as_ref()).await?;
    }
    let mut proposed = current.goal.clone();
    let at = Timestamp::now();
    if let Request::Change { change, .. } = &request {
        super::colleagues::authorize(node, &resident, current.goal.as_ref(), &mut author, change)?;
    }
    let change = state::Change { operation: &operation, author: author.clone(), turn, at };
    match &request {
        Request::Change { expected, change: requested, .. } => {
            if *expected != current.version {
                return Ok(Updated::Conflict { current: current.version });
            }
            // A goal done, or cleared, joins the earlier goals; a new one set
            // after it is a goal of its own (`world-goal.md`, 目标的历史).
            let replaced = match (requested, current.goal.as_ref()) {
                (UserChange::Clear, Some(goal)) => Some(goal.clone()),
                (UserChange::Open { .. }, Some(goal)) if goal.status == fastctx_types::goals::Status::Complete => {
                    Some(goal.clone())
                }
                _ => None,
            };
            if let Some(goal) = &replaced {
                // The previous goal must be archived before replacing it.
                let _through = fastctx_platform::doing::held_through("goal-archive");
                super::past::keep(node, goal, at).await?;
                if matches!(requested, UserChange::Open { .. }) {
                    proposed = None;
                }
            }
            match requested {
                UserChange::Clear => proposed = None,
                UserChange::Open { objective, standing } if proposed.is_none() => {
                    let owner = node
                        .residents
                        .about(&resident.resident)
                        .map(|(about, _)| about.origin)
                        .and_then(|origin| match origin {
                            fastctx_types::residents::Origin::Colleague { asked_by, .. } => {
                                Some(Owner::Conversation { address: asked_by })
                            }
                            _ => None,
                        })
                        .unwrap_or(Owner::User);
                    // The goal it serves. A read that failed is not taken for
                    // no goal: the opening fails and is asked again, since a
                    // goal opened without its parent would stay without it.
                    let parent = match &owner {
                        Owner::Conversation { address } => {
                            read(node, address, &account).await?.goal.map(|goal| goal.id)
                        }
                        Owner::User => None,
                    };
                    proposed = Some(state::open(
                        resident.clone(),
                        account.clone(),
                        owner,
                        objective.clone(),
                        *standing,
                        parent,
                        change,
                    )?);
                }
                requested => state::user(
                    proposed.as_mut().ok_or_else(|| Failure::not_run(words::NO_GOAL))?,
                    requested.clone(),
                    change,
                )?,
            }
        }
        Request::Mark { mark, .. } => {
            let Author::Resident { address } = &author else {
                return Err(Failure::refused(words::MAIN_ONLY));
            };
            if !super::same(node, address, &resident) {
                return Err(Failure::refused(words::MAIN_ONLY));
            }
            state::mark(proposed.as_mut().ok_or_else(|| Failure::not_run(words::NO_GOAL))?, mark.clone(), change)?;
        }
        Request::Read | Request::History { .. } | Request::Past => unreachable!(),
    }
    if node.is_me(&resident.machine)
        && matches!(&request, Request::Change { change: UserChange::Open { .. } | UserChange::Resume, .. })
        && let Some(goal) = proposed.as_mut()
    {
        goal.runtime.clears_stop = super::lifecycle::hold(node, &resident.resident)
            .await
            .map_err(failure)?
            .filter(|held| matches!(held.kind, super::lifecycle::HoldKind::UserStop))
            .map(|held| held.operation);
    }
    super::scope::keep_at(&directory, &account).await.map_err(failure)?;
    let mut intent = Intent {
        operation,
        resident: resident.clone(),
        input_hash,
        access: crate::record_access::current(),
        account,
        expected: current.version,
        proposed,
        at,
        phase: Phase::Prepared,
    };
    intents::keep(node, &directory, &intent).await.map_err(failure)?;
    super::recovery::schedule(node, resident);
    commit(node, &mut intent, Some((current, storage))).await
}

/// The caller holds the conversation's action gate; providers must not reacquire it.
pub(crate) async fn finish(node: &Arc<Node>, intent: &mut Intent) -> Result<Updated, Failure> {
    commit(node, intent, None).await
}

async fn commit(node: &Arc<Node>, intent: &mut Intent, initial: Option<Record>) -> Result<Updated, Failure> {
    // A prepared intent, its account CAS and the local receipt must stay
    // ordered with a stop, deletion and recovery of this same operation.
    let _through = fastctx_platform::doing::held_through("goal-write");
    let access = matches!(intent.phase, Phase::Prepared).then(|| intent.access.clone()).flatten();
    crate::record_access::within(access, finish_inner(node, intent, initial)).await
}

async fn finish_inner(node: &Arc<Node>, intent: &mut Intent, initial: Option<Record>) -> Result<Updated, Failure> {
    let directory = node.world.owner(&node.names(), &intent.resident);
    if let Phase::Conflict { current } = intent.phase {
        return Ok(Updated::Conflict { current });
    }
    if !intent.phase.pending() {
        return read(node, &intent.resident, &intent.account).await.map(|view| Updated::Goal { view: Box::new(view) });
    }
    let (mut current, storage) = match initial {
        Some(read) => read,
        None => loaded(node, &intent.resident, &intent.account).await?,
    };
    if matches!(intent.phase, Phase::Prepared) {
        let recorded = if let Some(goal) = &current.goal {
            goal.operation == intent.operation
                || goal.decisions.iter().any(|decision| decision.operation == intent.operation)
                || (current.version != intent.expected
                    && super::archive::contains(node, goal, &intent.operation).await?)
        } else {
            false
        };
        let cleared = intent.proposed.is_none()
            && current.goal.is_none()
            && current.version == intent.expected.unwrap_or(0).checked_add(1);
        if recorded || cleared {
            let version =
                intent.expected.unwrap_or(0).checked_add(1).ok_or_else(|| Failure::new("goal revision overflow"))?;
            intent.phase = Phase::Accepted { version };
            intents::keep(node, &directory, intent).await.map_err(failure)?;
        } else if current.version != intent.expected {
            super::archive::close(node, &intent.account, &intent.resident.resident, &intent.operation).await?;
            super::archive::for_resident(node, &intent.account, &intent.resident.resident).await?;
            intent.phase = Phase::Conflict { current: current.version };
            intent.proposed = None;
            intents::keep(node, &directory, intent).await.map_err(failure)?;
            return Ok(Updated::Conflict { current: current.version });
        } else {
            let body = match &intent.proposed {
                Some(goal) => Some(
                    super::archive::encode(node, &intent.account, goal, &intent.operation, intent.expected, storage)
                        .await?,
                ),
                None => None,
            };
            match bounded(node.goals.records.exchange(
                &intent.account,
                KIND,
                intent.resident.resident.as_str(),
                intent.expected,
                body,
            ))
            .await?
            {
                Exchanged::Written { version } => {
                    intent.phase = Phase::Accepted { version };
                    intents::keep(node, &directory, intent).await.map_err(failure)?;
                    current = read(node, &intent.resident, &intent.account).await?;
                }
                Exchanged::Conflict { current } => {
                    super::archive::close(node, &intent.account, &intent.resident.resident, &intent.operation).await?;
                    super::archive::for_resident(node, &intent.account, &intent.resident.resident).await?;
                    intent.phase = Phase::Conflict { current };
                    intent.proposed = None;
                    intents::keep(node, &directory, intent).await.map_err(failure)?;
                    return Ok(Updated::Conflict { current });
                }
            }
        }
    }
    let Phase::Accepted { version } = intent.phase else { unreachable!() };
    if crate::record_access::current().is_some() {
        return Box::pin(crate::record_access::within(None, finish_inner(node, intent, None))).await;
    }
    if current.version.is_none_or(|current| current < version) {
        return Err(Failure::new(fastctx_types::goals::words::LOST_REVISION));
    }
    if node.is_me(&intent.resident.machine) {
        super::replies::remember(node, &intent.resident.resident, &current).await.map_err(failure)?;
    }
    if let Some(goal) = &intent.proposed {
        super::reports::keep(node, goal).await?;
    }
    super::archive::close(node, &intent.account, &intent.resident.resident, &intent.operation).await?;
    if intent.proposed.is_none() && current.goal.is_none() {
        super::archive::for_resident(node, &intent.account, &intent.resident.resident).await?;
    }
    if node.is_me(&intent.resident.machine) && !node.residents.is_deleting(&intent.resident.resident) {
        apply(node, &intent.resident.resident, &current).await?;
    }
    intent.phase = if current.version == Some(version) {
        Phase::Applied { version }
    } else {
        Phase::Superseded { current: current.version }
    };
    intent.proposed = None;
    intents::keep(node, &directory, intent).await.map_err(failure)?;
    Ok(Updated::Goal { view: Box::new(current) })
}

pub(super) async fn apply(node: &Arc<Node>, resident: &ResidentId, view: &View) -> Result<(), Failure> {
    super::replies::remember(node, resident, view).await.map_err(failure)?;
    if let Some(goal) = &view.goal {
        super::reports::keep(node, goal).await?;
    }
    let mut installed = None;
    loop {
        let (text, accepted) = super::holding::apply(node, resident, view, installed.as_deref()).await?;
        if let Some(accepted) = accepted {
            return super::engine::timing(node, resident, &accepted).await;
        }
        bounded(node.goals.context.set(resident, "goal", &text, words::changed(view.goal.as_ref()))).await?;
        installed = Some(text);
    }
}

pub(crate) fn publish(node: &Node, resident: &ResidentId, view: &View) {
    node.goals.views.lock().insert(resident.clone(), view.clone());
    node.watchers.publish(
        resident,
        &fastctx_types::session::SessionEvent {
            at: Timestamp::now(),
            happened: fastctx_types::session::Happened::Changed {
                turn: None,
                change: fastctx_types::session::SessionChange::Goal {
                    goal: serde_json::json!({"world": true, "view": view}),
                },
            },
        },
    );
    super::engine::observe_view(node, resident, view);
    node.goals.changed.send_modify(|revision| *revision = revision.wrapping_add(1));
}

pub(crate) async fn bounded<T>(future: super::records::Reply<'_, T>) -> Result<T, Failure> {
    tokio::time::timeout(Duration::from_secs(60), future)
        .await
        .map_err(|_| Failure::new(fastctx_types::goals::words::PROVIDER_TIMEOUT))?
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

async fn authorize_current(
    node: &Arc<Node>,
    id: &ResidentId,
    view: &View,
    turn: Option<&str>,
    issued: Option<&super::submission::Issued>,
) -> Result<(), Failure> {
    let stale = || Failure::not_run("the goal or conversation changed after this command began");
    if view.pending.is_some() {
        return Err(stale());
    }
    if let Some(turn) = turn {
        let current = node.residents.now(id).ok_or_else(stale)?;
        if current.turn.as_deref().or(current.last_turn.as_deref()) != Some(turn) {
            return Err(stale());
        }
        let (node, id, turn) = (node.clone(), id.clone(), turn.to_owned());
        if fastctx_platform::task::blocking(move || crate::stops::requested_turn(&node, &id, &turn))
            .await
            .map_err(failure)?
        {
            return Err(stale());
        }
    }
    if let Some(issued) = issued {
        if issued.version.is_some() && issued.goal.as_deref() != view.goal.as_ref().map(|goal| goal.id.as_str()) {
            return Err(stale());
        }
        if view.goal.as_ref().is_some_and(|goal| {
            goal.decisions.iter().any(|decision| {
                decision.at >= issued.at
                    && matches!(
                        decision.kind.as_str(),
                        "paused" | "resumed" | "opened" | "edited" | "completed" | "blocked"
                    )
            }) || (goal.status != fastctx_types::goals::Status::Active && goal.changed_at >= issued.at)
        }) {
            return Err(stale());
        }
        if view.goal.is_none() && view.version != issued.version && issued.version.is_some() {
            return Err(stale());
        }
    }
    Ok(())
}
