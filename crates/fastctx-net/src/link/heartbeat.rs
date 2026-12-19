//! Heartbeats are periodic even when the workbench publishes updates in
//! between. A forced network check measures the line after dispatch.

use std::sync::Arc;
use std::time::Duration;

use fastctx_platform::sync::Mutex;
use tokio::sync::oneshot;
use tokio::time::Instant;

use super::{Inner, outgoing::Outgoing};
use crate::beats::{Beats, Probes};
use crate::pulse::Pulse;
use crate::wire::{HEARTBEAT, SILENCE, Up};

fn ping(inner: &Inner, pulse: &Pulse, n: u64, include_paths: bool) -> Up {
    let view = inner.view();
    Up::Ping {
        n,
        paths: (include_paths && view.direct_links).then(|| inner.paths()),
        took: Some(pulse.taken()),
        held: Some(inner.held_now.load(std::sync::atomic::Ordering::Acquire)),
        health: view.health.then(fastctx_platform::health::summary),
        workbench: inner.node.workbench(),
        numbers: inner.node.numbers().map(Box::new),
    }
}

pub(super) struct Check {
    pub started: Instant,
    pub deadline: Instant,
    written: oneshot::Receiver<()>,
}

impl Check {
    pub fn begin(inner: &Inner, up: &Outgoing, pulse: &Pulse) -> Result<Self, String> {
        let started = Instant::now();
        let written = up.send_first(ping(inner, pulse, 0, true))?;
        Ok(Self { started, deadline: started + inner.check_within(), written })
    }

    /// A short round-trip estimate cannot be applied to a check still
    /// waiting behind payload bytes. The normal silence limit still applies.
    pub fn waiting_for_write(&mut self, pulse: &Pulse) -> bool {
        let pending = matches!(self.written.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        if self.deadline < self.started + SILENCE && (pending || pulse.unconfirmed() >= 64 * 1024) {
            self.deadline = self.started + SILENCE;
            return true;
        }
        false
    }
}

pub(super) async fn run(
    inner: Arc<Inner>,
    up: Outgoing,
    pinged: Arc<Mutex<Probes>>,
    pulse: Arc<Pulse>,
    _beating: oneshot::Sender<()>,
) {
    let mut n = 0;
    let mut beats = Beats::from_now("link.heartbeat", "link.heartbeat.late");
    let mut clock = tokio::time::interval_at(Instant::now() + HEARTBEAT, HEARTBEAT);
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let number = tokio::select! {
            biased;
            _ = clock.tick() => {
                beats.beat();
                n += 1;
                pinged.lock().sent(n);
                n
            }
            () = inner.tell.notified() => 0,
        };
        let start = Instant::now();
        let result = up.write_first(ping(&inner, &pulse, number, number != 0)).await;
        let waited = start.elapsed();
        if waited >= Duration::from_secs(2) {
            inner.node.log(format!(
                "hub heartbeat {number} waited {waited:.1?} for the control writer, {} bytes unconfirmed",
                pulse.unconfirmed()
            ));
        }
        if result.is_err() {
            return;
        }
    }
}
