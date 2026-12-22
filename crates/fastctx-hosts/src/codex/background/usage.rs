//! Per-request observations outlive a dropped turn reply. Live delivery
//! never waits on the ledger while the app-server is dispatching events.

use super::Answer;
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    session::TurnTokens,
    usage_calls::{CallOutcome, CallPhase, CallTiming},
};
use std::sync::Arc;

pub struct Charge {
    pub thread: String,
    pub turn: Option<String>,
    pub model: String,
    pub service_tier: Option<String>,
    pub effort: Option<String>,
    pub sequence: u64,
    pub timing: CallTiming,
    pub phase: CallPhase,
    pub outcome: CallOutcome,
    pub tokens: Option<TurnTokens>,
}

pub type Usage = tokio::sync::mpsc::Sender<Arc<Charge>>;

/// The terminal receipt also covers a full live channel or a failed
/// ledger append. One batch belongs to one turn, even on a reused thread.
#[derive(Default, Clone)]
pub(super) struct Batch(Arc<Mutex<Vec<Arc<Charge>>>>);

impl Batch {
    pub fn push(&self, charge: Arc<Charge>) {
        self.0.lock().push(charge);
    }

    pub fn take(&self) -> Vec<Arc<Charge>> {
        std::mem::take(&mut *self.0.lock())
    }

    pub fn interrupted(&self, reason: &str) -> Result<Answer, String> {
        let charges = self.take();
        let model = charges.last().ok_or_else(|| reason.to_string())?.model.clone();
        Ok(Answer { model, charges, text: String::new(), result: Err(reason.to_owned()) })
    }
}
