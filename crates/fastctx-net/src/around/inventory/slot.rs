//! One in-flight lookup and one last good value per authorized projection.

use super::{Inventory, Key, Presence, Reading, Scope};
use crate::around::{Heard, Reachable, ask_known};
use fastctx_platform::{readings, sync::Mutex, task};
use jiff::Timestamp;
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{oneshot, watch},
    time::{Instant, timeout_at},
};

const TRUSTED: Duration = Duration::from_secs(300);
const LEGACY: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(10);

pub(super) struct Slot {
    pub scope: Scope,
    state: Mutex<State>,
}

struct State {
    presence: Presence,
    last: Option<(Timestamp, Arc<Heard>)>,
    ready: Option<Ready>,
    asking: Option<watch::Receiver<bool>>,
}

struct Ready {
    at: Instant,
    answer: Arc<Heard>,
    presence: Presence,
    _expiry: oneshot::Sender<()>,
}

impl Ready {
    fn valid_for(&self) -> Duration {
        match self.answer.as_ref() {
            Heard::Answered(_) if self.presence.number.is_some() => TRUSTED,
            Heard::Answered(_) => LEGACY,
            _ => RETRY,
        }
    }
}

impl Slot {
    pub fn new(scope: Scope, presence: Presence) -> Self {
        Self { scope, state: Mutex::new(State { presence, last: None, ready: None, asking: None }) }
    }

    pub fn observe(&self, presence: Presence) -> bool {
        let mut state = self.state.lock();
        let changed = state.presence != presence;
        if changed && state.presence.online != presence.online {
            state.ready = None;
        }
        state.presence = presence;
        changed
    }

    pub fn start(
        self: &Arc<Self>,
        inventory: &Inventory,
        key: &Key,
        target: &Reachable,
        mode: Reading,
    ) -> Option<watch::Receiver<bool>> {
        let mut state = self.state.lock();
        if !state.presence.online {
            return None;
        }
        if let Some(wait) = &state.asking {
            return Some(wait.clone());
        }
        if mode != Reading::Fresh
            && state
                .ready
                .as_ref()
                .is_some_and(|ready| ready.presence == state.presence && ready.at.elapsed() < ready.valid_for())
        {
            readings::counter("inventory.reused").add(1);
            return None;
        }
        let (finished, waiting) = watch::channel(false);
        state.asking = Some(waiting.clone());
        let presence = state.presence;
        let (slot, target, kind) = (Arc::downgrade(self), target.clone(), key.kind);
        let inner = Arc::downgrade(&inventory.inner);
        let turns = inventory.inner.turns.clone();
        let within = inventory.inner.within;
        task::spawn(async move {
            let until = Instant::now() + within;
            let answer = task::guarded(async {
                let Ok(Ok(_turn)) = timeout_at(until, turns.acquire_owned()).await else {
                    return Heard::Late("no inventory reader was available in time".into());
                };
                if slot.strong_count() == 0 {
                    return Heard::NoAnswer("the inventory request was withdrawn".into());
                }
                readings::counter("inventory.requested").add(1);
                ask_known(vec![target], |_| kind.call(), until.saturating_duration_since(Instant::now()))
                    .await
                    .pop()
                    .map_or_else(|| Heard::Late("no reply".into()), |(_, answer)| answer)
            })
            .await
            .unwrap_or_else(Heard::Late);
            let at = Instant::now();
            let (expiry, superseded) = oneshot::channel();
            let duration = {
                let Some(current) = slot.upgrade() else { return };
                let ready = Ready { at, answer: Arc::new(answer), presence, _expiry: expiry };
                let duration = ready.valid_for();
                let mut state = current.state.lock();
                match ready.answer.as_ref() {
                    Heard::Answered(_) => state.last = Some((Timestamp::now(), ready.answer.clone())),
                    Heard::NoAnswer(_) => state.last = None,
                    Heard::Offline(_) | Heard::Late(_) => {}
                }
                state.ready = Some(ready);
                state.asking = None;
                duration
            };
            finished.send_replace(true);
            if let Some(inner) = inner.upgrade() {
                (inner.changed)();
            }
            // A notification only wakes active readers. A newer observation
            // supersedes this timer without launching a second network call.
            if timeout_at(at + duration, superseded).await.is_ok() {
                return;
            }
            if slot.upgrade().is_some_and(|slot| slot.state.lock().ready.as_ref().is_some_and(|ready| ready.at == at))
                && let Some(inner) = inner.upgrade()
            {
                (inner.changed)();
            }
        });
        Some(waiting)
    }

    /// An explicit refusal discards the old value. Only an unconfirmed
    /// read may accompany a previous answer, and only on the live page.
    pub fn get(&self, mode: Reading, presence: Presence) -> Outcome {
        let state = self.state.lock();
        let mut outcome = Outcome::default();
        if !presence.online {
            outcome.problem = Some(Heard::Offline(presence.since));
        } else if state.asking.is_none()
            && let Some(ready) = &state.ready
        {
            match ready.answer.as_ref() {
                Heard::Answered(_) if ready.presence == presence || mode != Reading::AtOnce => {
                    outcome.value = Some(ready.answer.clone());
                    return outcome;
                }
                Heard::Answered(_) => {}
                failure => outcome.problem = Some(failure.clone()),
            }
        }
        if mode == Reading::AtOnce && !matches!(outcome.problem, Some(Heard::NoAnswer(_))) {
            if let Some((at, last)) = &state.last {
                readings::counter("inventory.retained").add(1);
                outcome.retained_at = Some(*at);
                outcome.value = Some(last.clone());
            }
        } else if outcome.problem.is_none() {
            outcome.problem = Some(Heard::Late("the inventory did not arrive in time".into()));
        }
        outcome
    }
}

#[derive(Default)]
pub(super) struct Outcome {
    pub value: Option<Arc<Heard>>,
    pub problem: Option<Heard>,
    pub retained_at: Option<Timestamp>,
}
