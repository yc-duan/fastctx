//! Give an authorized direct connection a chance to carry the first file.
//! The caller holds a demand for the entire stream, including the handshake.

use super::{Inner, MachineName};
use fastctx_types::AccountName;
use fastctx_types::access::Purpose;
use fastctx_types::remote::RemoteCall;
use std::time::Duration;

/// A failed dial should not delay a transfer by a full connection retry
/// cycle on networks where peers can only reach the hub.
const FIRST_LINK: Duration = Duration::from_secs(4);

pub(crate) fn file_stream(call: &RemoteCall) -> bool {
    matches!(
        call,
        RemoteCall::Upload { .. }
            | RemoteCall::StoreUpload { .. }
            | RemoteCall::Place { .. }
            | RemoteCall::ReadFile { .. }
            | RemoteCall::ReadAttachment { .. }
            | RemoteCall::CopySend { .. }
            | RemoteCall::CopyReceive { .. }
            | RemoteCall::CopyFetch { .. }
    )
}

impl Inner {
    fn may_wait_for_file(&self, to: &MachineName, account: &AccountName, purpose: Purpose) -> bool {
        let view = self.view();
        let Some((mine, other)) = view.me().zip(view.member(to)) else { return false };
        (!other.direct.is_empty() || (!mine.direct.is_empty() && other.is_machine()))
            && !view.directory.direct_withheld(mine, other, jiff::Timestamp::now())
            && view.admits(&view.me, account, to, purpose).is_ok()
            && !self.direct.stale(to)
    }

    pub(crate) async fn before_file(&self, to: &MachineName, account: &AccountName, purpose: Purpose) {
        if self.direct.link(to).is_some() || !self.may_wait_for_file(to, account, purpose) {
            return;
        }
        let deadline = tokio::time::Instant::now() + FIRST_LINK;
        let failed = self.direct.keepers.lock().get(to).map(|keeper| keeper.attempts.clone());
        let attempts = failed.as_ref().map(|count| count.load(std::sync::atomic::Ordering::Acquire));
        let mut first = true;
        loop {
            let changed = self.direct.transfers.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.direct.link(to).is_some() || !self.may_wait_for_file(to, account, purpose) {
                return;
            }
            if first {
                // Wake an existing backoff only. A dial already in flight
                // keeps its place, and concurrent uploads share it.
                if let Some(keeper) = self.direct.keepers.lock().get(to) {
                    keeper.needed.notify_waiters();
                }
                first = false;
            } else if failed
                .as_ref()
                .is_some_and(|count| Some(count.load(std::sync::atomic::Ordering::Acquire)) != attempts)
            {
                return;
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                return;
            }
        }
    }
}
