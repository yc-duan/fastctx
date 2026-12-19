//! A device has no local agent process. It does have an inventory of
//! remote machines and can wake the same readers as a desktop node.

use super::{Device, failed};
use crate::Error;
use fastctx_net::around::inventory::Inventory;
use fastctx_types::topics::{LOGINS, LOGINS_ELSEWHERE, TopicAt, TopicsAsk, TopicsTold};
use std::time::Duration;
use tokio::sync::watch;

pub(super) struct Subscriptions {
    pub cache: Inventory,
    run: String,
    revision: watch::Sender<u64>,
}

impl Subscriptions {
    pub fn new() -> Self {
        let revision = watch::Sender::new(1_u64);
        let moved = revision.clone();
        let cache = Inventory::new(Duration::from_secs(5), move || moved.send_modify(|n| *n += 1));
        Self { cache, run: format!("device-{}", jiff::Timestamp::now().as_nanosecond()), revision }
    }
}

impl Device {
    pub(crate) async fn inventory_topics(&self, request: TopicsAsk) -> Result<Option<TopicsTold>, Error> {
        request.validate().map_err(failed)?;
        if !request.known.iter().any(|at| matches!(at.topic.as_str(), LOGINS | LOGINS_ELSEWHERE)) {
            return Ok(None);
        }
        let mut moved = self.inventory.revision.subscribe();
        let run = self.inventory.run.clone();
        let snapshot = request.run.as_ref() != Some(&run);
        let wait = async {
            loop {
                let current = *moved.borrow_and_update();
                let changed: Vec<_> = request
                    .known
                    .iter()
                    .filter_map(|known| {
                        let revision = match known.topic.as_str() {
                            LOGINS | LOGINS_ELSEWHERE => current,
                            _ => 0,
                        };
                        (snapshot || revision != known.revision)
                            .then(|| TopicAt { topic: known.topic.clone(), revision })
                    })
                    .collect();
                if snapshot || !changed.is_empty() || moved.changed().await.is_err() {
                    return changed;
                }
            }
        };
        let changed = tokio::time::timeout(Duration::from_secs(25), wait).await.unwrap_or_default();
        Ok(Some(TopicsTold { run, changed }))
    }
}
