//! Serialize policy changes on the destination, never on a network hop.
//! If saving a stop fails, keep declining new actions until the owner
//! explicitly re-enables access or the device successfully saves the stop.
use super::station::Closing;
use crate::Node;
use fastctx_platform::{sync::Mutex, task};
use fastctx_types::{
    access::HubAccount,
    desktop::{Answer, Issue},
};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Default)]
pub(super) struct Device {
    writing: Mutex<()>,
    revision: AtomicU64,
    blocked: Mutex<BTreeSet<HubAccount>>,
}

impl Device {
    pub fn version(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub async fn enabled(node: &Arc<Node>, scope: &HubAccount) -> Result<(), Issue> {
        let (target, user) = (node.clone(), scope.clone());
        task::blocking(move || {
            let policy = &target.desktop.station.device;
            if policy.blocked.lock().contains(&user) {
                return Err(Issue::Disabled);
            }
            match crate::features::desktop_enabled(&target, &user) {
                Ok(true) => Ok(()),
                Ok(false) => Err(Issue::Disabled),
                Err(_) => Err(Issue::Unavailable),
            }
        })
        .await
    }

    pub async fn update(node: &Arc<Node>, scope: &HubAccount, enabled: bool) -> (Answer, Option<Closing>) {
        let (target, user) = (node.clone(), scope.clone());
        task::blocking(move || {
            let station = &target.desktop.station;
            let policy = &station.device;
            let _writer = policy.writing.lock();
            let closing = if enabled {
                if station.stopping(&user) {
                    return (Issue::Busy.answer(), None);
                }
                None
            } else {
                policy.blocked.lock().insert(user.clone());
                policy.revision.fetch_add(1, Ordering::Release);
                station.stop_account(&user)
            };
            let result = crate::features::desktop_set(&target, &user, enabled);
            if result.is_ok() {
                policy.blocked.lock().remove(&user);
            }
            policy.revision.fetch_add(1, Ordering::Release);
            (if result.is_ok() { Answer::Updated { enabled } } else { Issue::Unavailable.answer() }, closing)
        })
        .await
    }
}
