//! The assigned private computer consumes user deliveries, plan revisions
//! and turn endings. Idle time never starts a model turn. Retries reread
//! outstanding receipts, not entire conversation or archive snapshots.

use super::{
    Library, Node,
    agent::{Pool, Runner},
    feed::Feed,
    import::Import,
    progress::Tracker,
    report::Report,
    work,
};
use fastctx_types::memories::{Stage, problems};
use jiff::{SignedDuration, Timestamp};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

type Assignment = watch::Receiver<Option<Arc<Library>>>;

pub(super) async fn serve(node: Arc<Node>, mut selected: Assignment) {
    loop {
        let assignment = selected.borrow_and_update().clone();
        if let Some(library) = assignment {
            if selected.has_changed().is_err() {
                return;
            }
            if !library.current(&node) || !library.runner() {
                if selected.changed().await.is_err() {
                    return;
                }
                continue;
            }
            if let Err(error) = run(&node, &library, &mut selected).await
                && library.current(&node)
            {
                // Do not put server payloads or model input in an account record.
                node.log.line(format_args!("memory worker stopped: {}", error.chars().take(220).collect::<String>()));
                tokio::select! {
                    _=selected.changed()=>{},
                    ()=tokio::time::sleep(Duration::from_secs(60))=>{}
                }
            }
        } else if selected.changed().await.is_err() {
            return;
        }
    }
}

pub(super) fn enabled(node: &Node, library: &Library) -> bool {
    library.current(node) && library.runner() && crate::background::available(node, &library.settings.runner)
}

async fn run(node: &Arc<Node>, library: &Arc<Library>, selected: &mut Assignment) -> Result<(), String> {
    let mut report = Report::open(library).await?;
    if report.status.failed_turns >= problems::MAX_FAILED_TURNS {
        wait(selected, None).await;
        return Ok(());
    }
    if report.status.settings == library.revision
        && let Some(until) = report.status.retry
    {
        let delay = until.duration_since(Timestamp::now()).as_secs();
        if delay > 0 && wait(selected, Some(Duration::from_secs(delay as u64))).await {
            return Ok(());
        }
    }
    let result = follow(node, library, selected, &mut report).await;
    if let Err(why) = &result
        && library.current(node)
        && library.runner()
    {
        report.failed(library, why).await?;
    }
    result
}

async fn wait(selected: &mut Assignment, duration: Option<Duration>) -> bool {
    tokio::select! {
        _=selected.changed()=>true,
        ()=async{
            if let Some(duration)=duration{tokio::time::sleep(duration).await}
            else{std::future::pending::<()>().await}
        }=>false
    }
}

async fn follow(
    node: &Arc<Node>,
    library: &Arc<Library>,
    selected: &mut Assignment,
    report: &mut Report,
) -> Result<(), String> {
    let importing = library.settings.import.is_some();
    let mut feed = Feed::open(node, library, importing).await?;
    let mut tracker = Tracker::default();
    let mut imports = Import::open(library, &mut feed, &mut tracker, report).await?;
    let mut pool = Pool::default();
    let mut dirty = report.status.settings != library.revision || report.status.stage != Stage::Ready;
    let mut batch_count = 0;
    let mut last_pending = report.status.pending;
    while library.current(node) && library.runner() && !selected.has_changed().unwrap_or(true) {
        pool.expire(library);
        report.status.pending = if importing { 0 } else { feed.len() as u32 };
        imports.available(&mut feed);
        imports.describe(report);
        report.status.waiting_source = importing && !imports.pending() && report.status.remaining != 0;
        if importing && report.status.remaining == 0 {
            return report.finish_import(library).await;
        }
        if !importing
            && report.status.pending != 0
            && let Some(delay) = report.limited(library)
        {
            report.save(library, Stage::Limited).await?;
            wait(selected, Some(delay)).await;
            return Ok(());
        }
        let wake = if !importing && let Some(candidate) = feed.next(None) {
            let source = candidate.source.clone();
            match work::current(node, library, &mut tracker, candidate, None).await {
                Ok(None) => {
                    feed.done(&source, false);
                    continue;
                }
                Err(_) => {
                    feed.defer(&source);
                    continue;
                }
                Ok(Some(wake)) if wake.passages.is_empty() => {
                    tracker.save(library, &wake.ticket.name, wake.ticket.checkpoint).await?;
                    feed.done(&source, wake.ticket.more);
                    continue;
                }
                Ok(Some(wake)) => wake,
            }
        } else {
            // A retry can find all input already covered, or find no
            // eligible text. It clears a pending item without a model turn.
            if dirty || last_pending != report.status.pending {
                report.status.problem = None;
                report.status.retry = None;
                report.save(library, Stage::Ready).await?;
                last_pending = report.status.pending;
                dirty = false;
            }
            if !imports.pending() {
                tokio::select! {
                    expired=wait(selected,pool.timeout())=>if expired{return Ok(())}else{continue},
                    signal=feed.signal()=>{
                        feed.update(node,library,signal?).await;
                    }
                }
                continue;
            }
            let Some(wake) = imports.next(node, library, &mut feed, &mut tracker, report).await? else {
                batch_count += 1;
                dirty = batch_count >= 32 || !imports.pending();
                if dirty {
                    batch_count = 0
                }
                continue;
            };
            // A skipped or already checked source costs no turn. Do not
            // leave a finished migration waiting for the next UTC day.
            if let Some(delay) = report.limited(library) {
                imports.describe(report);
                report.save(library, Stage::Limited).await?;
                wait(selected, Some(delay)).await;
                return Ok(());
            }
            wake
        };
        if !enabled(node, library) {
            if !library.current(node) {
                return Ok(());
            }
            report.status.problem = Some(problems::WORKBENCH.into());
            report.status.retry = Some(Timestamp::now() + SignedDuration::from_secs(60));
            report.save(library, Stage::Waiting).await?;
            return Ok(());
        }
        let mut runner = Runner { node, library, feed: &mut feed, tracker: &mut tracker, report };
        let Some(outcome) = pool.process(&mut runner, wake).await? else {
            if library.current(node) && library.runner() {
                report.status.problem = None;
                if let Some(delay) = report.limited(library) {
                    report.save(library, Stage::Limited).await?;
                    wait(selected, Some(delay)).await;
                    return Ok(());
                }
                report.status.retry = Some(Timestamp::now() + SignedDuration::from_secs(2));
                report.save(library, Stage::Waiting).await?;
                wait(selected, Some(Duration::from_secs(1))).await;
            }
            return Ok(());
        };
        for record in outcome.received {
            let wake = record.wake;
            tracker.save(library, &wake.ticket.name, wake.ticket.checkpoint).await?;
            if wake.importing {
                imports.settled(library, &mut tracker, report, wake.ticket.more).await?;
            } else if let Some(source) = wake.source {
                // A newer revision may already be waiting on its
                // timeline. Do not erase its retry with this older receipt.
                feed.committed(&source, wake.ticket.more);
            }
        }
        report.completed();
        if importing {
            imports.describe(report);
            if report.status.remaining != 0 {
                report.save(library, Stage::Ready).await?;
            }
        }
        dirty = !importing;
    }
    Ok(())
}
