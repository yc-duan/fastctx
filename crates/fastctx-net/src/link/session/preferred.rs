//! Prepare the preferred control socket while a working route is still
//! connected. Racing all routes again after a successful probe can choose
//! the same forwarder on every attempt.

use super::{CallOn, Inner, Upstream, dial};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{sync::mpsc, task::JoinHandle};

const RETURN: Duration = Duration::from_secs(60);

pub(super) struct Prepared {
    route: Upstream,
    socket: dial::Dialed,
}

impl Prepared {
    pub(super) fn reason(&self) -> String {
        format!("{} takes sessions again", self.route)
    }

    /// A directory update may have withdrawn a route while we dialed.
    pub(super) fn take(self, current: &[Upstream]) -> Option<(usize, dial::Dialed)> {
        let at = current.iter().position(|route| *route == self.route)?;
        Some((at, self.socket))
    }
}

/// Voluntarily changing routes drops the same in-flight work as a lost
/// connection. Only defer a preference, never a forced reconnection.
pub(super) fn idle(inner: &Inner, generation: u64) -> bool {
    let route = CallOn::Hub(generation);
    inner.view_synced.load(std::sync::atomic::Ordering::Acquire) == generation
        && !inner.asks.pending_on(generation)
        && !inner.answers.pending_on(&route)
        && !inner.fetching_on(generation)
        && !inner.calls.lock().values().any(|waiting| waiting.on == route && !waiting.reopenable)
}

pub(super) fn watch(
    inner: &Arc<Inner>,
    generation: u64,
    tried: &[Upstream],
    address: SocketAddr,
    returned: mpsc::Sender<Box<Prepared>>,
) -> Option<JoinHandle<()>> {
    let (active, earlier) = tried.split_last()?;
    let mut preferred: Vec<_> = earlier.iter().map(|route| (route.clone(), route.clone())).collect();
    // When connected at a later hub address, try the earlier addresses but
    // retain the full advertised route for the session's identity.
    if let Upstream::Hub(addresses) = active
        && let Some(position) = addresses.iter().position(|dialed| *dialed == address)
        && position > 0
    {
        preferred.push((active.clone(), Upstream::Hub(addresses[..position].to_vec())));
    }
    if preferred.is_empty() {
        return None;
    }
    let weak = Arc::downgrade(inner);
    Some(fastctx_platform::task::spawn(async move {
        loop {
            tokio::time::sleep(RETURN).await;
            let Some(inner) = weak.upgrade() else { return };
            if !idle(&inner, generation) {
                continue;
            }
            for (route, candidate) in &preferred {
                if dial::probe(candidate, &inner.hub, inner.cert).await.is_err() {
                    continue;
                }
                let Ok(socket) = dial::dial_upstream(
                    candidate,
                    &inner.hub,
                    inner.cert,
                    crate::wire::CONTROL_PATH,
                    crate::wire::MAX_CONTROL_FRAME,
                )
                .await
                else {
                    continue;
                };
                if returned.send(Box::new(Prepared { route: route.clone(), socket })).await.is_err() {
                    return;
                }
                break;
            }
        }
    }))
}
