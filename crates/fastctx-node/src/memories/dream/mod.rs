//! Dream and daily organization share an account, never a thread or
//! tool authority. The normal dispatcher is the only admission point.

mod clock;
mod session;
pub(super) use clock::Clock;

use super::{Library, Node};
use fastctx_net::memories;
use fastctx_platform::sync::Mutex;
use fastctx_types::memories::dream::{KEY, Schedule, Update, View};
use jiff::Timestamp;
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

#[derive(Default)]
pub(super) struct Control {
    changed: watch::Sender<()>,
    grant: Mutex<Option<Grant>>,
}

struct Grant {
    run: String,
    key: String,
    until: Timestamp,
}

impl Control {
    pub fn changed(&self) {
        self.changed.send_replace(());
    }

    pub fn authorized(&self, run: &str) -> bool {
        self.grant.lock().as_ref().is_some_and(|p| p.run == run && p.until > Timestamp::now())
    }

    pub fn accepts(&self, key: &str, name: &str) -> bool {
        fastctx_types::memories::archive_tools(true).contains(&name)
            && self.grant.lock().as_ref().is_some_and(|p| p.key == key && p.until > Timestamp::now())
    }
}

async fn read(library: &Library) -> Result<View, String> {
    if !library.link.view().memory_dream {
        return Ok(View { version: None, schedule: None });
    }
    let (version, schedule) = memories::read::<Schedule>(&library.link, &library.account().account, KEY).await?;
    Ok(View { version, schedule })
}

async fn write(library: &Library, version: Option<u64>, update: Update) -> Result<u64, String> {
    memories::write(&library.link, &library.account().account, KEY, version, &update).await
}

fn here(library: &Library, schedule: &Schedule) -> bool {
    let view = library.link.view();
    memories::runner(&view, &library.account().account, schedule.runner.worker()).is_some_and(|m| m.name == view.me)
}

async fn follow(node: &Arc<Node>, library: &Arc<Library>) -> Result<(), String> {
    let mut changes = library.dream.changed.subscribe();
    while library.current(node) && library.settings.import.is_none() {
        changes.borrow_and_update();
        let view = read(library).await?;
        if let Some(schedule) = view.schedule.as_ref()
            && here(library, schedule)
            && let Some(run) = schedule.live(library.revision, Timestamp::now()).filter(|r| !r.accepted)
        {
            let receipt = write(library, view.version, Update::Accept { id: run.id.clone() }).await?;
            session::run(node, library, schedule, run, receipt).await;
            continue;
        }
        if changes.changed().await.is_err() {
            break;
        }
    }
    Ok(())
}

pub(super) async fn serve(node: Arc<Node>, mut selected: super::worker::Assignment) {
    loop {
        let current = selected.borrow_and_update().clone();
        if let Some(library) = current
            && library.link.view().memory_dream
        {
            tokio::select! {
                status=selected.changed()=>{ if status.is_err(){return;} continue; }
                result=follow(&node,&library)=>{
                    if result.is_err() && library.current(&node) {
                        tokio::select! {
                            _=selected.changed()=>{},
                            ()=tokio::time::sleep(Duration::from_secs(8))=>{},
                        }
                        continue;
                    }
                }
            }
        }
        if selected.changed().await.is_err() {
            return;
        }
    }
}
