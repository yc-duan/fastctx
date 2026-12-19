//! A due run waits for an empty dispatcher. The hub advances the original
//! wall-clock schedule at admission, skipping any intervening deadlines.

use super::{Library, Update, View, read, write};
use jiff::Timestamp;
use std::time::Duration;
use tokio::{sync::watch, time::Instant};

pub(in crate::memories) struct Clock {
    changed: watch::Receiver<()>,
    view: View,
    retry: Option<Instant>,
}

impl Clock {
    pub async fn open(library: &Library) -> Result<Self, String> {
        let changed = library.dream.changed.subscribe();
        Ok(Self { changed, view: read(library).await?, retry: None })
    }

    pub async fn paused(
        &mut self,
        library: &Library,
        selected: &mut super::super::worker::Assignment,
    ) -> Result<bool, String> {
        let mut waited = false;
        while let Some(run) = self.view.schedule.as_ref().and_then(|s| s.active.as_ref()) {
            if run.settings != library.revision || run.until <= Timestamp::now() {
                if !library.coordinator() {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    return Ok(true);
                }
                let update = Update::Expire { id: run.id.clone() };
                if write(library, self.view.version, update).await.is_err() {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                return Ok(true);
            }
            waited = true;
            let time = until(run.until);
            tokio::select! {
                _=selected.changed()=>return Ok(true),
                _=self.changed.changed()=>{},
                ()=tokio::time::sleep(time)=>{},
            }
            self.view = read(library).await?;
        }
        // Reopening the feed enumerates all changes since its durable
        // delivery checkpoints and recovers every pending owner message.
        Ok(waited)
    }

    pub async fn yield_if_due(&mut self, library: &Library) -> Result<bool, String> {
        if self.retry.is_some_and(|at| at > Instant::now()) {
            return Ok(false);
        }
        let Some(schedule) = self.view.schedule.as_ref() else { return Ok(false) };
        if schedule.live(library.revision, Timestamp::now()).is_some() {
            return Ok(true);
        }
        if !schedule.due(Timestamp::now()) {
            return Ok(false);
        }
        let request = Update::Start { settings: library.revision };
        match write(library, self.view.version, request).await {
            Ok(_) => Ok(true),
            Err(_) => {
                // Recover a lost grant receipt before considering any
                // ordinary work. An offline runner never blocks the queue.
                self.view = read(library).await?;
                self.retry = Some(Instant::now() + Duration::from_secs(30));
                Ok(self.view.schedule.as_ref().and_then(|s| s.live(library.revision, Timestamp::now())).is_some())
            }
        }
    }

    pub async fn refresh(&mut self, library: &Library) -> Result<(), String> {
        self.changed.borrow_and_update();
        self.view = read(library).await?;
        self.retry = None;
        Ok(())
    }

    // A competing signal can cancel this wait. Do not consume a notification
    // and then block on network I/O before the dispatcher observes it.
    pub async fn wait(&mut self, idle: bool) {
        let next = self
            .view
            .schedule
            .as_ref()
            .filter(|s| idle && s.on)
            .map(|s| self.retry.map_or_else(|| until(s.next), |at| at.saturating_duration_since(Instant::now())));
        tokio::select! {
            _=self.changed.changed()=>{},
            ()=async { if let Some(wait)=next { tokio::time::sleep(wait).await } else {std::future::pending::<()>().await} }=>{}
        }
    }
}

fn until(next: Timestamp) -> Duration {
    let ms = next.as_millisecond().saturating_sub(Timestamp::now().as_millisecond());
    Duration::from_millis(ms.clamp(20, 3_600_000) as u64)
}
