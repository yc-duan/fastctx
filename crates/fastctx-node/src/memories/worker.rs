//! Activity and correspondence wake the same organizer. A change is settled
//! when the organizer acknowledges its source, independently of host lifetime.

use super::{
    Library, Node,
    agent::{Pool, Runner},
    feed::Feed,
    import::Import,
    progress::Tracker,
    report::Report,
};
use fastctx_types::memories::{Stage, problems};
use jiff::{SignedDuration, Timestamp};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

pub(super) type Assignment = watch::Receiver<Option<Arc<Library>>>;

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

pub(super) fn enabled(node: &Node, library: &Library, key: &str) -> bool {
    library.current(node)
        && library.runner()
        && library.assigned(key)
        && crate::background::available(node, library.account(), library.settings.for_scope(key))
}

async fn run(node: &Arc<Node>, library: &Arc<Library>, selected: &mut Assignment) -> Result<(), String> {
    let mut report = Report::open(library).await?;
    if library.settings.import.is_some() && report.status.failures >= problems::MAX_FAILURES {
        wait(selected, None).await;
        return Ok(());
    }
    if library.settings.import.is_some()
        && report.status.settings == library.revision
        && let Some(until) = report.status.retry
    {
        let delay = until.duration_since(Timestamp::now()).as_secs();
        if delay > 0 && wait(selected, Some(Duration::from_secs(delay as u64))).await {
            return Ok(());
        }
    }
    let result = if library.settings.import.is_some() {
        follow(node, library, selected, &mut report).await
    } else {
        super::daily::serve(node, library, selected, &mut report).await
    };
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
    let mut feed = Feed::open(node, library, true).await?;
    let mut tracker = Tracker::default();
    let mut imports = Import::open(library, report).await?;
    let mut pool = Pool::default();
    let mut dirty =
        !report.status.can_message || report.status.settings != library.revision || report.status.stage != Stage::Ready;
    let mut begin_import = !report.status.awaiting_completion || report.status.settings != library.revision;
    if report.status.import_complete {
        return report.finish_import(library).await;
    }
    while library.current(node) && library.runner() && !selected.has_changed().unwrap_or(true) {
        pool.expire(library);
        report.status.pending = 0;
        let wake = if let Some(letter) = feed.mail.next(library, None, true).await? {
            letter
        } else if begin_import {
            imports.start()
        } else {
            if dirty {
                report.status.problem = None;
                report.status.retry = None;
                report.save(library, Stage::Ready).await?;
                dirty = false;
            }
            tokio::select! {
                expired=wait(selected,pool.timeout())=>if expired{return Ok(())},
                signal=feed.signal()=>feed.update(node,library,signal?).await,
            }
            continue;
        };
        if !enabled(node, library, wake.key()) {
            if !library.current(node) {
                return Ok(());
            }
            report.status.problem = Some(problems::WORKBENCH.into());
            report.status.retry = Some(Timestamp::now() + SignedDuration::from_secs(60));
            report.save(library, Stage::Waiting).await?;
            return Ok(());
        }
        let mut runner = Runner {
            node,
            library,
            selected: None,
            feed: &mut feed,
            tracker: &mut tracker,
            imports: &mut imports,
            report,
        };
        if !pool.process(&mut runner, wake).await? {
            if library.current(node) && library.runner() {
                report.status.problem = None;
                report.status.retry = Some(Timestamp::now() + SignedDuration::from_secs(2));
                report.save(library, Stage::Waiting).await?;
                wait(selected, Some(Duration::from_secs(1))).await;
            }
            return Ok(());
        };
        report.completed();
        if report.status.import_complete {
            return report.finish_import(library).await;
        }
        begin_import = false;
        report.status.awaiting_completion = true;
        report.save(library, Stage::Ready).await?;
        dirty = false;
    }
    Ok(())
}
