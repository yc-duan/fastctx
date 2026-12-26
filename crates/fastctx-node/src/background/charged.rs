//! The host may still be starting or stopping when the caller leaves.
//! Retain the thread and its login slot until we receive the turn receipt
//! or retire a host that never acknowledges the interruption.

use crate::turn_slots::Reservation;
use fastctx_hosts::codex::background::{Answer, Background, CONGESTED, Work};
use fastctx_types::memories::problems;
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tokio::sync::oneshot;

struct Running {
    work: Work,
    slot: Reservation,
    _host: Arc<Background>,
    interrupted: bool,
}

impl Running {
    fn report(self, result: &Result<Answer, String>) {
        let Ok(answer) = result else { return };
        self.slot.reported(answer.result.is_ok(), answer.result.as_ref().err().map(String::as_str) == Some(CONGESTED));
    }
}

pub(super) struct Charged(Option<Running>);

impl Charged {
    pub async fn start(
        host: &Arc<Background>,
        slot: Reservation,
        input: &str,
        schema: Option<Value>,
    ) -> Result<Self, String> {
        let (started, receive) = oneshot::channel();
        let (host, input) = (host.clone(), input.to_owned());
        fastctx_platform::task::spawn(async move {
            if started.is_closed() {
                return;
            }
            let result = host
                .start(&input, schema)
                .await
                .map(|work| Self(Some(Running { work, slot, _host: host, interrupted: false })));
            // If the caller left during turn/start, the undeliverable
            // handle still owns the interruption and accounting fence.
            let _ = started.send(result);
        });
        receive.await.map_err(|_| problems::UNFINISHED)?
    }
    pub async fn steer(&self, input: &str) -> Result<(), String> {
        self.0.as_ref().ok_or(problems::UNFINISHED)?.work.steer(input).await
    }
    pub async fn finish(&mut self) -> Result<Answer, String> {
        let result = self.0.as_mut().ok_or(problems::UNFINISHED)?.work.finish().await;
        self.0.take().expect("active turn").report(&result);
        result
    }
    pub async fn stop(&mut self) -> Result<Answer, String> {
        let running = self.0.as_mut().ok_or(problems::UNFINISHED)?;
        running.interrupted = true;
        let result = running.work.stop().await;
        if running.work.ended() {
            self.0.take().expect("active turn").report(&result);
        }
        result
    }
}

impl Drop for Charged {
    fn drop(&mut self) {
        let Some(mut running) = self.0.take() else { return };
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        fastctx_platform::task::spawn(async move {
            if !running.interrupted {
                let result = running.work.stop().await;
                if running.work.ended() {
                    return running.report(&result);
                }
            }
            if let Ok(result) = tokio::time::timeout(Duration::from_secs(55), running.work.finish()).await {
                running.report(&result);
            } else {
                fastctx_platform::readings::counter("background.unconfirmed_stop").add(1);
            }
        });
    }
}
