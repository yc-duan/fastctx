//! Listen before reading the inventory so a late machine always gets a
//! second frame. Only older nodes need periodic reads.

use crate::view::Sub;
use fastctx_client::{Error, World};
use fastctx_types::topics::{LOGINS, LOGINS_ELSEWHERE, TopicAt, TopicsAsk};
use std::time::Duration;

pub fn follow<T, U, F>(read: impl Fn(World) -> F + Send + 'static, wrap: fn(Result<Box<T>, String>) -> U) -> Sub
where
    T: Send + 'static,
    U: Send + 'static,
    F: Future<Output = Result<T, Error>> + Send + 'static,
{
    Sub::new("inventory", move |world, tell| async move {
        let mut request = TopicsAsk {
            run: None,
            known: [LOGINS, LOGINS_ELSEWHERE].map(|topic| TopicAt { topic: topic.to_string(), revision: 0 }).to_vec(),
        };
        loop {
            let mut supported = false;
            if let Ok(Some(reply)) = world.topics_when_supported(request.clone()).await {
                request.run = Some(reply.run);
                if reply.changed.is_empty() {
                    continue;
                }
                for update in reply.changed {
                    if let Some(one) = request.known.iter_mut().find(|one| one.topic == update.topic) {
                        one.revision = update.revision;
                    }
                }
                supported = request.known.iter().all(|one| one.revision != 0);
            }
            let result = read(world.clone()).await.map(Box::new).map_err(|error| error.to_string());
            let failed = result.is_err();
            if !tell.tell(wrap(result)) {
                return;
            }
            if failed || !supported {
                request.run = None;
                tokio::time::sleep(Duration::from_secs(if failed { 2 } else { 8 })).await;
            } else {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    })
}
