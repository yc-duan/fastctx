//! Whether Claude's safety classifier pauses and seals by itself on a login:
//! on unless a holder of the machine turned it off for that login. Whether
//! anything is done for an event is settled once, as the event is first
//! kept, in the same write of the ledger (`observe::events`): nothing is,
//! where the switch was off then or as the event's first trace was written,
//! then or once the switch is on again. An event kept while it was on is
//! done for whatever the switch says after. Pauses and seals made before
//! stay as they are; a holder's own pausing is untouched.
//!
//! The ledger is what each event is judged by, so it is written first and
//! stands as the node starts (`settle`); memory and the sidecar show it.

use super::{Risk, View, ledger};
use crate::Node;
use fastctx_types::AgentName;
use fastctx_types::access::HubAccount;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How a holder last set a login's automatic pausing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct AutoSet {
    pub(crate) login: LoginId,
    pub(crate) agent: AgentName,
    /// The login's directory, followed where the login moves.
    pub(crate) dir: PathBuf,
    pub(crate) off: bool,
    pub(crate) at: Timestamp,
    pub(crate) by: HubAccount,
    /// The spans it was off, the latest last, as many as `SPANS_KEPT`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) offs: Vec<Span>,
}

/// A span a login's automatic pausing was off: open while it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Span {
    pub(crate) from: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) until: Option<Timestamp>,
}

/// The most spans a setting keeps of when it was off.
const SPANS_KEPT: usize = 16;

impl AutoSet {
    /// Whether nothing is done for an event first kept now whose first trace
    /// was written at `written`, or within the turn that began at `began`
    /// and ended then, as the host tells of one: the switch is off, or was
    /// off at any of that time.
    pub(crate) fn lets_be(&self, began: Option<Timestamp>, written: Option<Timestamp>) -> bool {
        let Some(until) = written else { return self.off };
        let from = began.filter(|began| *began <= until).unwrap_or(until);
        self.off || self.offs.iter().any(|span| span.from <= until && span.until.is_none_or(|end| from < end))
    }

    /// `next`, as set after `previous`: the spans it was off carried on.
    pub(super) fn after(previous: Option<&AutoSet>, mut next: AutoSet) -> AutoSet {
        let mut offs = previous.map(|previous| previous.offs.clone()).unwrap_or_default();
        match (previous.is_some_and(|previous| previous.off), next.off) {
            (false, true) => offs.push(Span { from: next.at, until: None }),
            (true, false) => {
                if let Some(open) = offs.last_mut().filter(|span| span.until.is_none()) {
                    open.until = Some(next.at);
                }
            }
            _ => {}
        }
        if offs.len() > SPANS_KEPT {
            offs.drain(..offs.len() - SPANS_KEPT);
        }
        next.offs = offs;
        next
    }
}

impl Risk {
    /// Whether it is off on the login `dir` of `agent`.
    pub(crate) fn auto_off_at(&self, agent: &str, dir: &Path) -> bool {
        self.view()
            .auto
            .values()
            .any(|set| set.off && set.agent.as_str() == agent && crate::homes::same_dir(&set.dir, dir))
    }

    /// Turns the automatic pausing of `login`, the login `dir` of `agent`,
    /// off or on, as `by` asks: once `still` says the asker may still ask
    /// it, judged again as it is written.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn set_auto(
        &self,
        node: &Arc<Node>,
        agent: &AgentName,
        dir: &Path,
        login: LoginId,
        by: HubAccount,
        off: bool,
        still: impl Fn() -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        {
            let _changing = self.changing.lock().await;
            still()?;
            let set = AutoSet {
                login,
                agent: agent.clone(),
                dir: dir.to_path_buf(),
                off,
                at: Timestamp::now(),
                by,
                offs: Vec::new(),
            };
            let world = node.world.clone();
            let key = set.login.as_str().to_string();
            let set = {
                let world = world.clone();
                fastctx_platform::task::blocking(move || ledger::write_auto(&world, set))
                    .await
                    .map_err(|error| Failure::new(format!("keeping how automatic pausing is set: {error}")))?
            };
            self.apply(|view| {
                view.auto.insert(key, set);
            });
            if let Err(failure) = self.publish(&world).await {
                node.log.line(format_args!("showing how automatic pausing is set: {}", failure.message));
            }
        }
        crate::logins::pauses_changed(node);
        Ok(())
    }
}

/// Shows each login's switch as the ledger keeps it: what an event is
/// judged by. Whether the ledger could be read.
pub(super) fn settle(world: &fastctx_types::layout::WorldDir, log: &crate::log::Log, next: &mut View) -> bool {
    match ledger::auto(world) {
        Ok(kept) => {
            next.auto = kept.into_iter().map(|set| (set.login.as_str().to_string(), set)).collect();
            true
        }
        Err(error) => {
            log.line(format_args!("reading how automatic pausing is set: {error}"));
            false
        }
    }
}
