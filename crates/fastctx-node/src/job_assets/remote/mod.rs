//! Transfer closed output directly from the executor to its conversation.
//! The existing terminal job-facts letter creates the durable work. Files
//! stay pinned until the receiving scope acknowledges a verified archive.

mod compact;
mod queue;
mod receive;
mod request;
mod send;
mod store;
pub(crate) use queue::{remember_in, start};
pub(crate) use send::{serve, serve_compact};

use crate::Node;
use fastctx_net::{
    data::Stream,
    link::{Caller, Link},
};
use fastctx_types::{
    MachineName,
    access::{HubAccount, HubId},
    run::{Capture, JobRecord},
    session::Fingerprint,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};

const SMALL: u64 = 32 * 1024;
const PIECE: u64 = 1024 * 1024;
const HEADER_LIMIT: u64 = 16 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(120);

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Sender {
    account: HubAccount,
    opened: Timestamp,
    machine: MachineName,
    device: [u8; 32],
}

impl Sender {
    pub(crate) fn of(node: &Node, hub: &HubId, caller: &Caller) -> Option<Self> {
        node.assets.as_ref()?;
        let view = node.link_of(hub)?.view();
        if !view.collect_output {
            return None;
        }
        Some(Self {
            account: HubAccount { hub: hub.clone(), account: caller.account.clone() },
            opened: view.account(&caller.account)?.opened,
            machine: caller.machine.clone(),
            device: *caller.key.as_bytes(),
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Transfer {
    sender: Sender,
    capture: Capture,
}

impl Transfer {
    /// A short id is unique only on the executor. The suffix separates
    /// concurrent jobs on different computers and subsequent id reuse.
    fn name(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.sender.device);
        hash.update(self.capture.resident.as_str().as_bytes());
        hash.update(self.capture.started.as_nanosecond().to_be_bytes());
        hash.update(self.capture.call.as_bytes());
        let suffix = format!("{:x}", hash.finalize());
        // The longest item appends "/output/" and a 16-digit offset within 64 bytes.
        format!("{}~{:.24}", self.capture.job, suffix)
    }

    fn valid(&self, node: &Node, link: &Link) -> bool {
        let view = link.view();
        let who = &self.sender.account;
        link.view_current()
            && view.collect_output
            && view.hub == who.hub
            && view.account(&who.account).is_some_and(|a| !a.locked && a.opened == self.sender.opened)
            && view.member(&self.sender.machine).is_some_and(|member| {
                member.key.as_bytes() == &self.sender.device && view.rights(&who.account, &member.name).hands
            })
            && node
                .residents
                .about(&self.capture.resident)
                .is_some_and(|(about, _)| node.serves(&about.acting, &who.hub, &who.account))
            && !node.residents.is_deleting(&self.capture.resident)
    }
}

#[derive(Serialize, Deserialize)]
struct Header {
    job: Box<JobRecord>,
    stderr: Option<Fingerprint>,
}

#[derive(Default, Serialize, Deserialize)]
struct Positions {
    output: u64,
    stderr: u64,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Receipt {
    job: fastctx_types::JobId,
    started: Timestamp,
    output: Fingerprint,
    stderr: Option<Fingerprint>,
}

impl Receipt {
    fn new(capture: &Capture, stderr: Option<Fingerprint>) -> Self {
        Self { job: capture.job.clone(), started: capture.started, output: capture.output.clone(), stderr }
    }
}
